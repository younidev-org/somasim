"""Drive the extracted SomaSim Studio package with Tauri's native WebDriver."""
import json
from pathlib import Path
import sys
import subprocess
import time
from tempfile import mkdtemp
from urllib.error import HTTPError
from urllib.request import Request, urlopen

base = "http://127.0.0.1:4444"
app = str(Path(sys.argv[1]).resolve())
work = Path(mkdtemp(prefix="somasim-studio-smoke-"))
full = "--full" in sys.argv


def request(method, path, payload=None):
    data = None if payload is None else json.dumps(payload).encode()
    req = Request(base + path, data=data, method=method,
                  headers={"Content-Type": "application/json"})
    try:
        with urlopen(req, timeout=30) as response:
            return json.load(response)["value"]
    except HTTPError as error:
        raise RuntimeError(error.read().decode()) from error


def wait(check, seconds=15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = check()
        if result:
            return result
        time.sleep(.2)
    raise RuntimeError("Timed out waiting for " + str(check))


session = request("POST", "/session", {
    "capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": app}}}
})["sessionId"]
route = f"/session/{session}"


def run(js, *args):
    return request("POST", route + "/execute/sync", {"script": js, "args": args})


def click(label):
    return run("""
    const button = [...document.querySelectorAll('button')]
      .find(button => (button.getAttribute('aria-label') || button.textContent) === arguments[0]);
    if (!button || button.disabled) return false;
    button.click();
    return true;
    """, label)

def enabled(label):
    return run("""
    return [...document.querySelectorAll('button')]
      .some(button => (button.getAttribute('aria-label') || button.textContent) === arguments[0] && !button.disabled);
    """, label)


def fill(selector, value):
    run("""
    const input = document.querySelector(arguments[0]);
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value').set.call(input, arguments[1]);
    input.dispatchEvent(new Event('input', { bubbles: true }));
    """, selector, value)


def text(selector):
    return run("return document.querySelector(arguments[0])?.textContent", selector) or ""


def select(selector, value):
    run("""
    const input = document.querySelector(arguments[0]);
    input.value = arguments[1];
    input.dispatchEvent(new Event('change', { bubbles: true }));
    """, selector, value)


def finish():
    def outcome():
        status = text(".status").strip()
        if status == "failed":
            raise RuntimeError(text(".error") + "\n" + text("pre"))
        return status == "succeeded"
    wait(outcome, 210)


def check_rust_run(condition):
    path = Path(text(".path"))
    record = json.loads((path / "run.json").read_text())
    assert record["engine"] == "rust"
    assert record["condition"] == condition
    assert (path / "vtk/cells.pvd").is_file()
    if "--compare-cli" in sys.argv:
        cli = Path(sys.argv[sys.argv.index("--compare-cli") + 1]).resolve()
        replay = work / f"cli-{path.name}"
        subprocess.run(
            [cli, "run", path / "inputs", replay, "--condition", condition],
            check=True,
        )
        for subdirectory in ("inputs", "results", "vtk"):
            native = path / subdirectory
            reproduced = replay / subdirectory
            files = sorted(file.name for file in native.iterdir())
            assert files == sorted(file.name for file in reproduced.iterdir())
            for name in files:
                assert (native / name).read_bytes() == (reproduced / name).read_bytes(), name
        assert (path / "resolved.json").read_bytes() == (replay / "resolved.json").read_bytes()
    return str(path)


def conditions():
    return run("return [...document.querySelectorAll('.condition select option')].map(option => option.value)")


try:
    wait(lambda: run("return document.querySelector('textarea')?.value.includes('bounds_um')"))
    assert run("return document.querySelector('#example').value") == "cell-division"
    assert run("return !document.querySelector('[aria-label=Backend]')"), "Studio still offers backend selection"
    wait(lambda: enabled("Run model"))
    select("#example", "tumor-spheroid")
    wait(lambda: enabled("Run model") and conditions() == ["normal", "reduced"])
    if full:
        assert click("Run model")
        finish()
        wait(lambda: "".join(filter(str.isdecimal, text(".counts strong"))) == "1100")
        check_rust_run("normal")
    select("#example", "oxygen-spheroid")
    wait(lambda: enabled("Run model") and conditions() == ["normal", "reduced"])
    if full:
        select(".condition select", "reduced")
        assert click("Run model")
        finish()
        wait(lambda: text(".counts strong") == "12 total")
        assert click("Next frame")
        wait(lambda: text(".counts tbody tr td:last-child") == "12")
        assert "Oxygen range" in text(".counts")
        oxygen_path = check_rust_run("reduced")
    select("#example", "cell-division")
    wait(lambda: enabled("Run model") and not conditions())
    run("document.querySelector('.editor').open = true")
    fill("#model-path", str(work / "copied-model"))
    wait(lambda: click("Save as new copy"))
    wait(lambda: "copy saved" in text(".notice"))
    assert (work / "copied-model/cells.yaml").exists()
    assert click("Open")
    wait(lambda: enabled("Open") and run("return document.querySelector('#example').value === ''"))
    assert not enabled("Run model")
    assert click("cells.yaml")
    initial = run("return document.querySelector('textarea').value")
    assert "count: 1" in initial
    fill("textarea", initial.replace("count: 1", "count: 2"))
    wait(lambda: click("Validate"))
    wait(lambda: "validated" in text(".notice"))
    if full:
        assert click("Run model")
        finish()
        wait(lambda: int("".join(filter(str.isdecimal, text(".counts strong"))) or 0) == 2)
        assert click("Play")
        wait(lambda: not text(".timeline output").startswith("0 /"))
        assert click("Pause")
        assert "120 min" in text(".timeline output")
        assert click("Fit cells")
        assert click("Next frame")
        select('[aria-label="Playback speed"]', "2")
        wait(lambda: click("Play") or click("Replay"))
        wait(lambda: enabled("Replay"), 35)
        assert text(".timeline output") == "120 / 120 min"
        run("document.querySelector('.run-details').open = true")
        path = check_rust_run("standard")
        fill("#run-path", oxygen_path)
        wait(lambda: click("Open run"))
        wait(lambda: text(".path") == oxygen_path and text(".counts strong") == "12 total")
        fill("#run-path", path)
        wait(lambda: click("Open run"))
        wait(lambda: text(".path") == path and text(".counts strong") == "2 total")
        assert run("return document.querySelector('.canvas-host canvas') !== null")
        assert click("cells.yaml")
        cells = run("return document.querySelector('textarea').value")
        fill("textarea", cells.replace("growth_um3_per_min: 16", "growth_um3_per_min: 0").replace("    divide_at_um: 10\n", ""))
        assert click("experiment.yaml")
        experiment = run("return document.querySelector('textarea').value")
        fill("textarea", experiment.replace("steps: 120", "steps: 100000000").replace("snapshot_interval: 2", "snapshot_interval: 100000000"))
        wait(lambda: click("Validate"))
        wait(lambda: click("Run model"))
        wait(lambda: click("Stop run"), 20)
        wait(lambda: text(".status").strip() == "cancelled", 30)
    print("Packaged Studio workflow passed." if full else "Packaged Studio editor workflow passed.")
finally:
    request("DELETE", route)
