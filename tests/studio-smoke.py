"""Drive the extracted SomaSim Studio package with Tauri's native WebDriver."""
import json
from pathlib import Path
from shutil import copytree
import struct
import sys
import subprocess
import time
from tempfile import mkdtemp
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from zipfile import ZipFile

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

def edit_soma(source):
    """Use Monaco's keyboard and paste handlers to replace the open draft."""
    wait(lambda: enabled("Validate"))
    wait(lambda: run("""
        const input = document.querySelector('.monaco-editor textarea');
        if (!input) return false;
        input.focus();
        const editor = input.closest('.monaco-editor');
        // A headless display can set activeElement without a native focus event.
        if (document.activeElement === input && !editor.classList.contains('focused')) {
            input.dispatchEvent(new FocusEvent('focus'));
        }
        return document.activeElement === input && editor.classList.contains('focused');
    """))
    run("""
        const selectAll = new KeyboardEvent('keydown', {
            key: 'a', code: 'KeyA', ctrlKey: true,
            bubbles: true, cancelable: true,
        });
        // Monaco resolves this shortcut using the legacy WebKit keyboard code.
        Object.defineProperty(selectAll, 'keyCode', { value: 65 });
        document.activeElement.dispatchEvent(selectAll);
    """)
    wait(lambda: run("return !!document.querySelector('.monaco-editor .selected-text')"))
    run("""
        const clipboard = new DataTransfer();
        clipboard.setData('text/plain', arguments[0]);
        document.activeElement.dispatchEvent(new ClipboardEvent('paste', {
            clipboardData: clipboard, bubbles: true, cancelable: true,
        }));
    """, source)


def check_editor_completion():
    """Accept a real Monaco suggestion while editing an incomplete Soma block."""
    original = Path(__file__).resolve().parents[1] / "examples/projects/cell-division/model.soma"
    edit_soma("CELL founder:\n    Gro")
    wait(lambda: run("""
        return Array.from(document.querySelectorAll('.monaco-editor .view-line'))
            .some(line => line.textContent.trim() === 'Gro');
    """))
    run("""
        const trigger = new KeyboardEvent('keydown', {
            key: ' ', code: 'Space', ctrlKey: true, bubbles: true, cancelable: true,
        });
        Object.defineProperty(trigger, 'keyCode', { value: 32 });
        document.activeElement.dispatchEvent(trigger);
    """)
    wait(lambda: "Growth" in text(".suggest-widget.visible"))
    assert "Threads" not in text(".suggest-widget.visible")
    run("""
        const accept = new KeyboardEvent('keydown', {
            key: 'Enter', code: 'Enter', bubbles: true, cancelable: true,
        });
        Object.defineProperty(accept, 'keyCode', { value: 13 });
        document.activeElement.dispatchEvent(accept);
    """)
    wait(lambda: "Growth =" in text(".monaco-editor .view-lines").replace("\u00a0", " "))
    edit_soma(original.read_text())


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
    path = Path(text(".run-details .path"))
    record = json.loads((path / "run.json").read_text())
    assert record["engine"] == "rust"
    assert record["condition"] == condition
    assert (path / "vtk/cells.pvd").is_file()
    if "--compare-cli" in sys.argv:
        cli = Path(sys.argv[sys.argv.index("--compare-cli") + 1]).resolve()
        replay = work / f"cli-{path.name}"
        budget = record.get("execution", {})
        workers = "all" if budget.get("automatic") else str(budget.get("requested_threads", record["threads"]))
        subprocess.run(
            [cli, "run", path / "inputs/model.soma", replay, "--condition", condition, "--threads", workers],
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


def workspace(name):
    return run("""
        const tab = document.getElementById(arguments[0] + '-tab');
        const panel = document.getElementById(tab.getAttribute('aria-controls'));
        return tab.getAttribute('aria-selected') === 'true' && !panel.hidden;
    """, name)


def workspace_shortcut(key):
    run("""
        document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {
            key: arguments[0], altKey: true, bubbles: true, cancelable: true,
        }));
    """, key)


def toggle_theme():
    run("document.querySelector('.settings > summary').click()")
    assert click("Dark theme")
    run("document.querySelector('.settings').open = false")


def run_shortcut(from_editor=False):
    run("""
        const target = arguments[0] ? document.querySelector('.soma-editor textarea') : window;
        target.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'Enter', ctrlKey: true, bubbles: true, cancelable: true,
        }));
    """, from_editor)


def tracer_peak_position():
    """Find the warm peak of the 0–8 µM scale in the rendered viewport."""
    screenshot = request("GET", route + "/screenshot")
    return request("POST", route + "/execute/async", {"script": """
        const done = arguments[arguments.length - 1];
        const image = new Image();
        image.onerror = () => done(false);
        image.onload = () => {
            const view = document.querySelector('.canvas-host').getBoundingClientRect();
            const canvas = document.createElement('canvas');
            canvas.width = image.naturalWidth;
            canvas.height = image.naturalHeight;
            const context = canvas.getContext('2d');
            context.drawImage(image, 0, 0);
            const scale = image.naturalWidth / innerWidth;
            const width = Math.floor(view.width * scale);
            const pixels = context.getImageData(view.left * scale, view.top * scale,
                view.width * scale, view.height * scale).data;
            let x = 0, y = 0, count = 0;
            for (let i = 0; i < pixels.length; i += 4) {
                if (pixels[i] <= 145 || pixels[i + 1] <= 110 || pixels[i + 2] >= 95) continue;
                x += (i / 4) % width;
                y += Math.floor((i / 4) / width);
                count++;
            }
            done(count ? [view.left + x / (count * scale), view.top + y / (count * scale)] : false);
        };
        image.src = 'data:image/png;base64,' + arguments[0];
    """, "args": [screenshot]})

def click_viewport(position):
    x, y = map(round, position)
    request("POST", route + "/actions", {"actions": [{
        "type": "pointer", "id": "probe-mouse", "parameters": {"pointerType": "mouse"},
        "actions": [{"type": "pointerMove", "x": x, "y": y, "origin": "viewport"},
                    {"type": "pointerDown", "button": 0}, {"type": "pointerUp", "button": 0}],
    }]})


def viewport_background():
    """Sample an empty corner of the composited viewport, away from its controls."""
    screenshot = request("GET", route + "/screenshot")
    return request("POST", route + "/execute/async", {"script": """
        const done = arguments[arguments.length - 1];
        const image = new Image();
        image.onerror = () => done(false);
        image.onload = () => {
            const view = document.querySelector('.canvas-host').getBoundingClientRect();
            const scale = image.naturalWidth / innerWidth;
            const canvas = document.createElement('canvas');
            canvas.width = canvas.height = 1;
            const context = canvas.getContext('2d');
            context.drawImage(image, Math.round((view.left + view.width * .15) * scale),
                Math.round((view.top + view.height * .13) * scale), 1, 1, 0, 0, 1, 1);
            done([...context.getImageData(0, 0, 1, 1).data].slice(0, 3));
        };
        image.src = 'data:image/png;base64,' + arguments[0];
    """, "args": [screenshot]})


def check_scientific_playback(path):
    """Open the same extinction fixture used by the ParaView and vtk.js readback checks."""
    assert click("Preview founders")
    wait(lambda: run("return document.querySelector('.canvas-host canvas')?.width > 300"))
    run("document.querySelector('.settings > summary').click()")
    assert run("return !!document.querySelector('[aria-label=Skybox]')"), "Skybox setting is missing"
    select('[aria-label="Skybox"]', "off")
    background_off = viewport_background()
    select('[aria-label="Skybox"]', "light")
    assert run("return localStorage.getItem('somasim.skybox')") == "light"
    run("document.querySelector('.settings').open = false")
    assert min(viewport_background()) > 145, "Light skybox did not render"
    run("document.querySelector('#run-files > summary').click()")
    fill("#run-path", path)
    wait(lambda: click("Open run"))
    open_panel("Cell counts")
    open_panel("Named regions")
    wait(lambda: text(".counts strong") == "1 total" and enabled("Fit cells"))
    assert min(viewport_background()) > 145, "Skybox was lost when loading a run"
    assert "pulse" in text(".region-summary")
    run("document.querySelector('#run-files').open = false")
    run("document.querySelector('.field-controls input[type=checkbox]').click()")
    select('[aria-label="Camera view"]', "perspective")
    run("document.querySelector('.settings > summary').click()")
    select('[aria-label="Skybox"]', "studio")
    assert 35 <= min(viewport_background()) < 145, "Studio skybox did not render"
    select('[aria-label="Skybox"]', "off")
    run("document.querySelector('.settings').open = false")
    assert viewport_background() == background_off, "Disabling the skybox did not restore the background"
    select('[aria-label="Camera view"]', "z")
    assert click("Fit cells")
    select('[aria-label="Probe mode"]', "cell")
    click_viewport(run("""
        const view = document.querySelector('.canvas-host').getBoundingClientRect();
        return [view.left + view.width / 2, view.top + view.height / 2];
    """))
    wait(lambda: "Cell #1" in text(".probe-readout") and "1 µm diameter" in text(".probe-readout"))
    fill('[aria-label="Snapshot timeline"]', "2")
    wait(lambda: "Cell absent" in text(".probe-readout"))
    fill('[aria-label="Snapshot timeline"]', "0")
    wait(lambda: "Cell #1" in text(".probe-readout"))
    run("document.querySelector('.field-controls input[type=checkbox]').click()")
    select('[aria-label="Scalar field"]', "tracer")
    wait(lambda: text(".slice-position") == "Z = 2 µm")
    select('[aria-label="Slice axis"]', "0")
    wait(lambda: text(".slice-position") == "X = 2 µm")
    fill('[aria-label="Slice index"]', "1")
    wait(lambda: text(".slice-position") == "X = 1 µm")
    select('[aria-label="Camera view"]', "x")
    select('[aria-label="Probe mode"]', "field")
    click_viewport(wait(tracer_peak_position))
    wait(lambda: "8 µM" in text(".probe-readout") and "Grid node 1, 2, 3" in text(".probe-readout"))
    # Opening the display options should keep the same canvas and slice geometry.
    assert run("""
        const view = document.querySelector('.canvas-host');
        const height = view.getBoundingClientRect().height;
        const panel = document.querySelector('.field-display-options');
        panel.querySelector('summary').click();
        return panel.open && view.getBoundingClientRect().height === height;
    """)
    fill('[aria-label="Field opacity"]', "0.5")
    wait(lambda: run("return document.querySelector('[aria-label=\"Field opacity\"]').value === '0.5'"))
    run("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))")
    assert run("return !document.querySelector('.field-display-options').open")
    fill('[aria-label="Snapshot timeline"]', "2")
    wait(lambda: text(".timeline output") == "0.3 / 0.3 min"
         and text(".counts strong") == "0 total"
         and text(".empty-frame") == "No cells at this step."
         and text(".slice-position") == "X = 1 µm")
    fill('[aria-label="Snapshot timeline"]', "0")
    wait(lambda: text(".timeline output") == "0 / 0.3 min"
         and text(".counts strong") == "1 total"
         and not text(".empty-frame"))
    # Reattach the same cached field after hiding it. The previous color scale still applies.
    select('[aria-label="Scalar field"]', "")
    wait(lambda: not run("return !!document.querySelector('[aria-label=\"Slice axis\"]')"))
    select('[aria-label="Scalar field"]', "tracer")
    wait(lambda: text(".slice-position") == "X = 2 µm" and text(".field-scale").endswith("8 µM"))
    run("document.querySelector('.field-display-options > summary').click()")
    assert run("return document.querySelector('[aria-label=\"Field opacity\"]').value === '0.5'")
    # The screenshot locator needs an opaque pixel to distinguish the peak from the background.
    fill('[aria-label="Field opacity"]', "1")
    run("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))")
    fill('[aria-label="Slice index"]', "1")
    wait(lambda: text(".slice-position") == "X = 1 µm")
    click_viewport(wait(tracer_peak_position))
    wait(lambda: "8 µM" in text(".probe-readout"))
    assert not text(".error")
    assert "WebGL is unavailable" not in text(".viewport")
    print("Packaged Studio skybox, vtk.js probes, overlays, and empty-frame scrubbing passed.")


def open_panel(label):
    if enabled(f"Close {label}"):
        return
    # Wait for the option itself because a placement menu can be replaced while a run opens.
    wait(lambda: run("""
        const menu = document.querySelector('.panel-menu');
        const option = Array.from(menu?.querySelectorAll('button') ?? [])
            .find(button => !button.disabled && button.textContent === arguments[0]);
        if (!option) return false;
        menu.open = true;
        option.click();
        return true;
    """, label))


def check_simulation_panels():
    """Run Cell division and check optional panels and stable field inputs."""
    assert run("return document.querySelector('#example').value") == "cell-division"
    assert click("Run model")
    finish()
    assert not run("return !!document.querySelector('.result-dock')")
    open_panel("Cell counts")
    wait(lambda: text(".counts strong") == "1 total")
    run("document.querySelector('.panel-menu > summary').click()")
    assert "Measurements" in text(".panel-menu-options")  # Cell division declares Count colony.
    run("document.querySelector('.canvas-host').dispatchEvent(new PointerEvent('pointerdown', {bubbles: true}))")
    assert not run("return document.querySelector('.panel-menu').open")
    select('[aria-label="Scalar field"]', "oxygen")
    wait(lambda: "Z =" in text(".slice-position"))
    field_width = lambda: run("return document.querySelector('[aria-label=\"Scalar field\"]').offsetWidth")
    width = field_width()
    fill('[aria-label="Slice index"]', "1")
    assert field_width() == width
    for window_width in (800, 1200):
        request("POST", route + "/window/rect", {"width": window_width, "height": 760})
        wait(lambda: run("return Math.abs(window.innerWidth - arguments[0]) < 50", window_width))
        assert field_width() == width
        assert run("return document.querySelector('.canvas-host').clientWidth > 0")
    request("POST", route + "/window/maximize", {})
    wait(lambda: run("return window.innerWidth > 1200"))
    assert field_width() == width
    assert click("Close Cell counts")
    assert not run("return !!document.querySelector('.result-dock')")
    path = work / "without-measurements.soma"
    source = Path("examples/projects/cell-division/model.soma").read_text()
    path.write_text(source.split("\nMEASUREMENTS:")[0])
    assert click("Open model")
    fill("#model-path", str(path))
    wait(lambda: click("Open"))
    wait(lambda: "Model opened" in text(".notice"))
    wait(lambda: click("Run model"))
    finish()
    run("document.querySelector('.panel-menu').open = true")
    assert "Measurements" not in text(".panel-menu-options")
    print("Cell division panel and window-resizing checks passed.")


def check_parallel_workers():
    """Select CPU workers in packaged Studio and check the effective run record."""
    assert run("return document.querySelector('#example').value") == "cell-division"
    assert run("""return document.querySelector('[aria-label="CPU workers"]').value""") == "all"
    assert click("Run model")
    finish()
    run("document.querySelector('#run-files').open = true")
    path = Path(check_rust_run("standard"))
    record = json.loads((path / "run.json").read_text())
    settings = record["execution"]
    assert settings["automatic"] and record["snapshot_contacts"]
    assert settings["requested_threads"] == settings["effective_threads"] >= 1
    assert settings["mode"] == ("rayon" if settings["effective_threads"] > 1 else "sequential")
    assert text(".worker-count").startswith(str(settings["effective_threads"]))
    summary = json.loads((path / "results/index.json").read_text())
    assert summary["snapshots"][-1]["total"] == 128
    print(f"Packaged Studio worker selection passed ({settings['effective_threads']} effective).")


def check_measurements(source):
    """Run authored measurements, check synchronized replay, and save both capture types."""
    assert click("Open model")
    fill("#model-path", source)
    wait(lambda: click("Open"))
    wait(lambda: "Model opened" in text(".notice"))
    wait(lambda: click("Run model"))
    finish()
    open_panel("Measurements")
    wait(lambda: run("return document.querySelectorAll('.measurement-charts figure').length === 7"))
    assert "Count receivers In tissue" in text(".measurement-charts")
    assert "Mean cue In tissue" in text(".measurement-charts")
    assert "20 µM" in text(".measurement-charts")
    record = check_rust_run("standard")

    if run("return document.querySelector('.analysis-resize').getClientRects().length > 0"):
        assert run("""
        const divider = document.querySelector('.analysis-resize');
        const before = Number(divider.getAttribute('aria-valuenow'));
        divider.dispatchEvent(new KeyboardEvent('keydown', {key:'ArrowRight', bubbles:true}));
        return before;
        """) < wait(lambda: run("return Number(document.querySelector('.analysis-resize').getAttribute('aria-valuenow'))"))
    fill('[aria-label="Snapshot timeline"]', "1")
    wait(lambda: "16 µM" in text(".measurement-charts"))
    for format in ("points", "bars", "table", "scatter"):
        select(".measurement-builder select", format)
        assert run("return document.querySelector('.measurement-builder select').value") == format
    select(".measurement-builder select", "line")
    select('[aria-label="Scalar field"]', "cue")
    wait(lambda: "Z = 0" in text(".slice-position"))

    def png_size(path):
        header = path.read_bytes()[:24]
        assert header[:8] == b"\x89PNG\r\n\x1a\n"
        return struct.unpack(">II", header[16:24])

    for mode in ("viewport", "analysis"):
        wait(lambda: click("Save PNG"))
        select(".screenshot-dialog select", mode)
        if mode == "viewport":
            run("document.querySelector('.screenshot-dialog input[type=checkbox]').click()")
        output = work / f"{mode}.png"
        fill("#screenshot-path", str(output))
        run("document.querySelector('.screenshot-dialog form').requestSubmit()")
        wait(lambda: output.is_file() and "Screenshot saved" in text(".notice"))
        assert min(png_size(output)) > 200
    viewport_size = png_size(work / "viewport.png")
    analysis_size = png_size(work / "analysis.png")
    assert analysis_size[0] >= viewport_size[0] and analysis_size[1] > viewport_size[1]

    assert click("Close Measurements")
    wait(lambda: run("return !document.querySelector('.measurement-panel')"))
    open_panel("Measurements")
    wait(lambda: "16 µM" in text(".measurement-charts"))

    relocated = work / "relocated-run"
    copytree(record, relocated)
    run("document.querySelector('#run-files').open = true")
    fill("#run-path", str(relocated))
    wait(lambda: click("Open run"))
    wait(lambda: "20 µM" in text(".measurement-charts"))
    print(f"Packaged authored measurements and both PNG captures passed ({work}).")


def open_saved_run(path):
    run("document.querySelector('#run-files').open = true")
    fill("#run-path", str(path))
    wait(lambda: click("Open run"))
    wait(lambda: text(".run-details .path") == str(path))
    wait(lambda: enabled("Next frame"))


def compare_kidney_runs(root):
    reopened = Path((root / "reopen-path.txt").read_text())
    open_saved_run(reopened)
    run("document.querySelector('.run-comparison').open = true")
    assert click("Use open run as A")
    right = '.comparison-input:nth-of-type(2) input'
    fill(right, str(root / "unsupplied-cadence"))
    assert click("Compare runs")
    wait(lambda: "3 shared times" in text(".comparison-summary"))
    assert "12 min" in text(".comparison-summary") and "−168" in text(".comparison-summary").replace("-", "−")
    assert run("""
        return [...document.querySelectorAll('.comparison-table tbody tr:last-child > *')]
            .map(cell => Number(cell.textContent));
    """) == [12, 192, 24, -168]
    assert click("Swap A and B")
    assert run("""
        return [...document.querySelectorAll('.comparison-table tbody tr:last-child > *')]
            .map(cell => Number(cell.textContent));
    """) == [12, 24, 192, 168]
    fill(right, str(root / "missing-run"))
    assert not text(".comparison-summary")
    assert click("Compare runs")
    wait(lambda: "Run B:" in text(".run-comparison .error"))
    assert click("Use open run as B")
    assert not text(".run-comparison .error")
    assert click("Compare runs")
    wait(lambda: "3 shared times" in text(".comparison-summary"))
    assert text(".run-details .path") == str(reopened)
    assert text(".timeline output").startswith("0 /")
    print("Packaged run comparison and restart reopen passed.")


def check_acceptance(root):
    """Run authored projects, recover from invalid input, cancel, and verify exports."""
    def load(path):
        assert click("Open model")
        fill("#model-path", str(path))
        wait(lambda: click("Open"))
        wait(lambda: "Model opened" in text(".notice"))

    def validate():
        wait(lambda: click("Validate"))
        wait(lambda: "validated" in text(".notice"))

    def simulate(name, end_time):
        previous = text(".run-details .path")
        wait(lambda: click("Run model"))
        wait(lambda: text(".run-details .path") not in ("", previous), 30)
        finish()
        path = Path(text(".run-details .path"))
        assert click("Next frame")
        wait(lambda: run("return Number(document.querySelector('.canvas-host')?.dataset.renderedStep) > 0"))
        assert text(".timeline output").endswith(f" / {end_time} min")
        assert any((path / "vtk").rglob("*.vtp"))
        assert any((path / "vtk").rglob("*.vti"))
        wait(lambda: click("Save PNG"))
        output = root / f"{name}.png"
        fill("#screenshot-path", str(output))
        run("document.querySelector('.screenshot-dialog form').requestSubmit()")
        wait(lambda: output.is_file() and "Screenshot saved" in text(".notice"))
        assert output.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n"
        return path

    founder = Path("examples/projects/cell-division/model.soma").read_text()
    wait(lambda: click("Editor"))
    edit_soma(founder.replace("Growth = 16 um3/min", "Growth ="))
    wait(lambda: click("Validate"))
    wait(lambda: text(".error"))
    wait(lambda: run("return !!document.querySelector('.monaco-editor .squiggly-error')"))
    edit_soma(founder.replace("Growth = 16 um3/min", "Growth = 8 um3/min"))
    validate()
    assert click("Save as")
    fill("#model-path", str(root / "founder.somaproj"))
    wait(lambda: click("Save copy"))
    wait(lambda: "copy saved" in text(".notice"))
    founder_run = simulate("founder", 120)
    settings = json.loads((founder_run / "resolved.json").read_text())
    assert settings["populations"][0]["growth_um3_per_step"] == 8

    load(root / "tumor.somaproj")
    wait(lambda: "baseline_untreated" in conditions())
    validate()
    simulate("tumor", 20)

    load(Path("examples/projects/bacteria-kidney/bacteria-kidney.somaproj").resolve())
    wait(lambda: conditions() == ["supplied", "unsupplied"])
    select(".condition select", "supplied")
    validate()
    kidney = simulate("kidney", 12)
    assert json.loads((kidney / "results/index.json").read_text())["snapshots"][-1]["total"] == 192

    wait(lambda: click("Editor"))
    edit_soma(founder.replace("Growth = 16 um3/min", "Growth = 0 um3/min")
              .replace("    DivideAt = 10 um\n", "").replace("Steps = 120", "Steps = 100000000")
              .replace("SnapshotInterval = 2", "SnapshotInterval = 100000000"))
    validate()
    wait(lambda: click("Run model"))
    wait(lambda: click("Stop run"), 30)
    wait(lambda: text(".status").strip() == "cancelled")
    (root / "reopen-path.txt").write_text(str(kidney))
    print("Packaged founder, authored tumor, kidney, invalid input, cancellation, playback, and exports passed.")


try:
    wait(lambda: enabled("Run model"))
    if "--acceptance" in sys.argv:
        check_acceptance(Path(sys.argv[sys.argv.index("--acceptance") + 1]).resolve())
        raise SystemExit(0)
    if "--compare-saved" in sys.argv:
        compare_kidney_runs(Path(sys.argv[sys.argv.index("--compare-saved") + 1]).resolve())
        raise SystemExit(0)
    if "--parallel" in sys.argv:
        check_parallel_workers()
        raise SystemExit(0)
    if "--panels" in sys.argv:
        check_simulation_panels()
        raise SystemExit(0)
    if "--playback" in sys.argv:
        check_scientific_playback(str(Path(sys.argv[sys.argv.index("--playback") + 1]).resolve()))
        raise SystemExit(0)
    if "--measurements" in sys.argv:
        check_measurements(str(Path(sys.argv[sys.argv.index("--measurements") + 1]).resolve()))
        raise SystemExit(0)
    assert run("return document.querySelector('#example').value") == "cell-division"
    assert run("return !document.querySelector('[aria-label=Backend]')"), "Studio still offers backend selection"
    wait(lambda: enabled("Run model"))
    assert enabled("Run current model") and enabled("Open saved run")
    assert click("Preview founders")
    wait(lambda: text("#viewer-heading") == "Placement preview")
    assert click("Close preview")
    wait(lambda: enabled("Run current model"))
    for theme in ("light", "dark"):
        changed = run("return document.documentElement.dataset.theme") != theme
        if changed:
            toggle_theme()
        wait(lambda: run("return document.documentElement.dataset.theme === arguments[0]", theme))
        if changed:
            assert run("return localStorage.getItem('somasim.theme') === arguments[0]", theme)
        assert run(r"""
            const button = document.querySelector('.run-command');
            const [red, green, blue] = getComputedStyle(button).backgroundColor.match(/\d+/g).map(Number);
            const right = document.querySelector('.app-toolbar').getBoundingClientRect().right;
            return green > red && green > blue && right - button.getBoundingClientRect().right < 14
                && button.querySelector('svg[aria-hidden=true]') !== null
                && button.querySelector('kbd').textContent === 'Ctrl+Enter';
        """)
    assert workspace("simulation")
    workspace_shortcut("2")
    wait(lambda: workspace("editor"))
    wait(lambda: run("return !!document.querySelector('.soma-editor .monaco-editor textarea')"))
    assert run("""
        const results = document.querySelector('.result-dock');
        return (!results || results.getClientRects().length === 0)
            && document.activeElement.id === 'editor-tab'
            && document.getElementById('simulation-tab').tabIndex === -1;
    """)
    # The outline can free editor space without destroying Monaco or its text buffer.
    assert click("Model outline")
    assert run("return document.querySelector('#model-outline').hidden && !!document.querySelector('.monaco-editor textarea')")
    assert click("Model outline")
    assert run("return !document.querySelector('#model-outline').hidden")
    assert click("Collapse ENVIRONMENT")
    wait(lambda: not enabled("Field oxygen"))
    assert click("Expand ENVIRONMENT")
    wait(lambda: enabled("Field oxygen"))
    fill('[aria-label="Filter model outline"]', "oxygen")
    wait(lambda: enabled("Field oxygen") and enabled("ENVIRONMENT") and not enabled("EXPERIMENT"))
    assert click("Field oxygen")
    wait(lambda: text(".monaco-editor .active-line-number") == "7")
    fill('[aria-label="Filter model outline"]', "")
    for theme, background in (("dark", "rgb(21, 29, 37)"), ("light", "rgb(250, 251, 252)")):
        if not run("return document.documentElement.dataset.theme === arguments[0]", theme):
            toggle_theme()
        wait(lambda: run("""
            const editor = document.querySelector('.monaco-editor');
            const samples = ['CELL', 'Growth', '16', 'um3/min', '@FixedConcentration'];
            const tokens = [...editor.querySelectorAll('.view-line span span')];
            const colors = samples.map(sample => {
                const token = tokens.find(token => token.textContent === sample);
                return token && getComputedStyle(token).color;
            });
            const bounds = [...editor.querySelectorAll('.view-line')].find(line => line.textContent.includes('Bounds'));
            const boundsUnit = [...(bounds?.querySelectorAll('span span') ?? [])]
                .find(token => token.textContent === 'um');
            return getComputedStyle(editor.querySelector('.monaco-editor-background')).backgroundColor === arguments[0]
                && colors.every(Boolean) && new Set(colors).size === samples.length
                && boundsUnit && getComputedStyle(boundsUnit).color === colors[3];
        """, background))
    check_editor_completion()
    workspace_shortcut("ArrowRight")
    wait(lambda: workspace("simulation"))
    run("""
        document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'ArrowLeft', bubbles: true, cancelable: true,
        }));
    """)
    wait(lambda: workspace("editor"))
    workspace_shortcut("1")
    wait(lambda: workspace("simulation"))
    run("document.querySelector('#run-files > summary').click()")
    wait(lambda: run("return document.getElementById('run-files').open"))
    assert run("return [...document.querySelectorAll('#example option')].map(option => option.value)") == [
        "cell-division", "bacteria-kidney", "assignment-2",
    ]
    select("#example", "assignment-2")
    assignment_conditions = [
        f"{layout}_{treatment}"
        for layout in ("baseline", "cd8_exclusion", "tam_clustering", "caf_clustering")
        for treatment in ("untreated", "blockade")
    ]
    wait(lambda: enabled("Run model") and conditions() == assignment_conditions)
    select(".condition select", "cd8_exclusion_blockade")
    assert click("Preview placement")
    open_panel("Founder placement")
    wait(lambda: "760 seeded cells" in text(".placement-summary"))
    assert "tumor_mask" in text(".placement-summary")
    assert click("Close preview")
    select("#example", "bacteria-kidney")
    wait(lambda: enabled("Run model") and conditions() == ["supplied", "unsupplied"])
    if full:
        select(".condition select", "unsupplied")
        assert click("Run model")
        finish()
        open_panel("Cell counts")
        wait(lambda: text(".counts strong") == "24 total")
        assert "nutrient range" in text(".counts").lower()
        kidney_path = check_rust_run("unsupplied")
    select("#example", "cell-division")
    wait(lambda: enabled("Run model") and not conditions())
    assert click("Editor")
    wait(lambda: workspace("editor"))
    assert click("New project")
    fill("#model-path", str(work / "new-model.somaproj"))
    wait(lambda: click("Create project"))
    wait(lambda: "Project created" in text(".notice"))
    with ZipFile(work / "new-model.somaproj") as archive:
        assert "CELL founder" in archive.read("model.soma").decode()
    assert click("Save as")
    fill("#model-path", str(work / "copied-model.somaproj"))
    wait(lambda: click("Save copy"))
    wait(lambda: "copy saved" in text(".notice"))
    assert (work / "copied-model.somaproj").exists()
    project = work / "copied-model.somaproj"
    with ZipFile(project) as archive:
        initial = archive.read("model.soma").decode()
    assert click("Open model")
    assert click("Open")
    wait(lambda: "Model opened" in text(".notice"))
    assert "Count = 1" in initial
    wait(lambda: run("return !!document.querySelector('.monaco-editor textarea')"))
    draft = "# 🧫 draft\n" + initial.replace("Diameter = 8 um", "Diameter =")
    edit_soma(draft)
    wait(lambda: "Unsaved changes" in text(".document-status"))
    workspace_shortcut("ArrowRight")
    wait(lambda: workspace("simulation"))
    workspace_shortcut("ArrowLeft")
    wait(lambda: workspace("editor") and "Unsaved changes" in text(".document-status"))
    run_shortcut(from_editor=True)
    wait(lambda: text(".error"))
    assert workspace("editor")
    wait(lambda: run("""
        const line = [...document.querySelectorAll('.monaco-editor .view-line')]
            .find(line => line.textContent.includes('Diameter'));
        // Monaco draws diagnostics in a separate layer aligned with the source lines.
        return !!line && [...document.querySelectorAll('.monaco-editor .squiggly-error')]
            .some(marker =>
                Math.abs(marker.getBoundingClientRect().top - line.getBoundingClientRect().top) < 1);
    """))
    assert run("""
        return performance.getEntriesByType('resource').every(entry => {
            const url = new URL(entry.name);
            return (url.protocol === location.protocol && url.host === location.host)
                || url.hostname === 'ipc.localhost' || url.protocol === 'data:';
        });
    """), "Studio requested an external editor resource"
    assert click("Save")
    wait(lambda: "Model saved" in text(".notice"))
    with ZipFile(project) as archive:
        assert archive.read("model.soma").decode() == draft
    assert click("Open model")
    assert click("Open")
    wait(lambda: text(".error") and run("""
        return [...document.querySelectorAll('.monaco-editor .view-line')]
            .some(line => line.textContent.replaceAll('\u00a0', ' ').trim() === 'Diameter =');
    """))
    edited = initial.replace("Count = 1", "Count = 2")
    edit_soma(edited)
    if not full:
        wait(lambda: click("Validate"))
        wait(lambda: "validated" in text(".notice"))
    wait(lambda: "Unsaved changes" in text(".document-status")
         and run("return !document.querySelector('.monaco-editor .squiggly-error')"))
    assert click("Save")
    wait(lambda: "Model saved" in text(".notice"))
    with ZipFile(project) as archive:
        assert archive.read("model.soma").decode() == edited
    if full:
        run_shortcut(from_editor=True)
        wait(lambda: workspace("simulation"))
        finish()
        wait(lambda: int("".join(filter(str.isdecimal, text(".counts strong"))) or 0) == 2)
        assert click("Play")
        wait(lambda: not text(".timeline output").startswith("0 /"))
        assert click("Pause")
        assert "120 min" in text(".timeline output")
        playhead = text(".timeline output")
        workspace_shortcut("2")
        wait(lambda: workspace("editor"))
        workspace_shortcut("1")
        wait(lambda: workspace("simulation"))
        assert text(".timeline output") == playhead
        wait(lambda: click("Fit cells"))
        assert click("Next frame")
        select('[aria-label="Playback speed"]', "2")
        wait(lambda: click("Play") or click("Replay"))
        wait(lambda: enabled("Replay"), 35)
        assert text(".timeline output") == "120 / 120 min"
        run("document.querySelector('.run-details').open = true")
        path = check_rust_run("standard")
        fill("#run-path", kidney_path)
        wait(lambda: text(".run-details .path") == kidney_path and text(".counts strong") == "24 total")
        fill("#run-path", path)
        wait(lambda: click("Open run"))
        wait(lambda: text(".run-details .path") == path and text(".counts strong") == "2 total")
        assert run("return document.querySelector('.canvas-host canvas') !== null")
        assert click("Editor")
        wait(lambda: workspace("editor"))
        wait(lambda: run("return !document.querySelector('.soma-editor').closest('[hidden]')"))
        edit_soma(edited.replace("Growth = 16 um3/min", "Growth = 0 um3/min")
             .replace("    DivideAt = 10 um\n", "")
             .replace("Steps = 120", "Steps = 100000000")
             .replace("SnapshotInterval = 2", "SnapshotInterval = 100000000"))
        wait(lambda: click("Validate"))
        wait(lambda: click("Run model"))
        wait(lambda: run("return !!document.querySelector('progress[aria-label=\"Simulation steps\"]')"))
        wait(lambda: click("Stop run"), 20)
        wait(lambda: text(".status").strip() == "cancelled", 30)
        assert click("Editor")
        wait(lambda: workspace("editor"))
        wait(lambda: run("return !document.querySelector('.soma-editor').closest('[hidden]')"))
        edit_soma(edited)
        wait(lambda: click("Validate"))
        wait(lambda: enabled("Run model"))
        assert click("Run model")
        finish()
        wait(lambda: text(".counts strong") == "2 total")
    print("Packaged Studio workflow passed." if full else "Packaged Studio editor workflow passed.")
finally:
    request("DELETE", route)
