"""Drive the extracted SomaSim Studio package with Tauri's native WebDriver."""
import json
from pathlib import Path
import sys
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


try:
    wait(lambda: run("return document.querySelector('textarea')?.value.includes('bounds_um')"))
    assert run("return document.querySelector('#example').value") == "cell-division"
    wait(lambda: enabled("Run model"))
    select("#example", "tumor-spheroid")
    wait(lambda: enabled("Run model") and run("return document.querySelector('.condition select')?.options.length === 2"))
    select("#example", "cell-division")
    wait(lambda: enabled("Run model") and not run("return !!document.querySelector('.condition select')"))
    run("document.querySelector('.editor').open = true")
    fill("#model-path", str(work / "copied-model"))
    wait(lambda: click("Save as new copy"))
    wait(lambda: "copy saved" in text(".notice"))
    assert (work / "copied-model/cells.yaml").exists()
    assert click("Open")
    wait(lambda: enabled("Open"))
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
        path = text(".path")
        fill("#run-path", path)
        wait(lambda: click("Open run"))
        wait(lambda: enabled("Open run"))
        wait(lambda: bool(text(".counts strong")))
        assert run("return document.querySelector('.canvas-host canvas') !== null")
        wait(lambda: click("Run model"))
        wait(lambda: click("Stop run"), 20)
        wait(lambda: text(".status").strip() == "cancelled", 30)
    print("Packaged Studio workflow passed." if full else "Packaged Studio editor workflow passed.")
finally:
    request("DELETE", route)
