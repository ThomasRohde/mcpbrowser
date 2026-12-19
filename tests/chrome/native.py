"""Windows-only smoke checks using messages addressed to the test HWND.

Run with Python 3.11+, pywin32, Node and a local build. The mouse, keyboard
and clipboard of the foreground application are not test inputs. See README
for the separate physical pointer and cross-application OLE checks.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager, ExitStack
import ctypes
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from time import monotonic, sleep

import win32api
import win32con as wc
import win32gui as gui
import win32process

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
USER = ctypes.windll.user32


def until(predicate, description, timeout=15):
    deadline = monotonic() + timeout
    while monotonic() < deadline:
        try:
            result = predicate()
            if result:
                return result
        except (FileNotFoundError, PermissionError, json.JSONDecodeError):
            pass
        sleep(0.08)
    raise RuntimeError(f"Timed out waiting for {description}")


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")


@contextmanager
def server(directory, name):
    log = directory / (name + ".log")
    with log.open("wb") as stream:
        process = subprocess.Popen(
            ["node", str(HERE / (name + ".mjs")), str(directory)],
            cwd=directory, stdout=stream, stderr=subprocess.STDOUT,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        try:
            endpoint = until(lambda: log.read_text(encoding="utf-8").splitlines(),
                             f"{name} server")[0]
            if not re.fullmatch(r"http://127\.0\.0\.1:\d+/(?:v1)?", endpoint):
                raise ValueError(f"{name} must be a loopback fixture")
            yield endpoint
        finally:
            if process.poll() is None:
                process.terminate()
            process.wait(10)


def find_window(pid):
    matches = []

    def collect(hwnd, _):
        if (win32process.GetWindowThreadProcessId(hwnd)[1] == pid
                and gui.GetClassName(hwnd) == "Zed::Window"
                and gui.GetWindowText(hwnd) == "Ternlet"):
            matches.append(hwnd)

    gui.EnumWindows(collect, None)
    return matches[0] if matches else None


class Desktop:
    def __init__(self, process, directory):
        self.process = process
        self.profile = directory / "Ternlet/Profiles/Default"
        self.hwnd = until(lambda: find_window(process.pid), "the isolated Ternlet HWND", 30)
        self.resize(1280, 720)

    def verify(self):
        if (self.process.poll() is not None
                or win32process.GetWindowThreadProcessId(self.hwnd)[1] != self.process.pid):
            raise RuntimeError("The test browser exited. No input sent.")

    def resize(self, width, height):
        for _ in range(2):
            self.verify()
            self.scale = USER.GetDpiForWindow(self.hwnd) / 96.0
            x, y, x1, y1 = gui.GetWindowRect(self.hwnd)
            _, _, w, h = gui.GetClientRect(self.hwnd)
            gui.SetWindowPos(self.hwnd, wc.HWND_BOTTOM, 32, 32,
                             round(width * self.scale) + x1 - x - w,
                             round(height * self.scale) + y1 - y - h,
                             wc.SWP_SHOWWINDOW | wc.SWP_NOACTIVATE)
            sleep(0.32)

    def post(self, message, value, param):
        self.verify()
        gui.PostMessage(self.hwnd, message, value, param)

    def key(self, key):
        data = (win32api.MapVirtualKey(key, 0) << 16) | 1
        self.post(wc.WM_KEYDOWN, key, data)
        self.post(wc.WM_KEYUP, key, data | 0xc0000000)
        sleep(0.16)

    def text(self, value):
        for letter in value:
            self.post(wc.WM_CHAR, ord(letter), 1)
        sleep(0.24)

    def point(self, x, y):
        return (round(y * self.scale) << 16) | round(x * self.scale)

    def click(self, x, y, *, middle=False):
        pt = self.point(x, y)
        self.post(wc.WM_MOUSEMOVE, 0, pt)
        sleep(0.08)
        self.post(wc.WM_MBUTTONDOWN if middle else wc.WM_LBUTTONDOWN,
                  wc.MK_MBUTTON if middle else wc.MK_LBUTTON, pt)
        sleep(0.08)
        self.post(wc.WM_MBUTTONUP if middle else wc.WM_LBUTTONUP, 0, pt)
        sleep(0.25)

    def drag(self, x, y, end, *, cancel=False):
        start = self.point(x, y)
        self.post(wc.WM_MOUSEMOVE, 0, start)
        sleep(0.1)
        self.post(wc.WM_LBUTTONDOWN, wc.MK_LBUTTON, start)
        sleep(0.09)
        for i in range(1, 21):
            pt = self.point(x + (end - x) * i / 20, y)
            self.post(wc.WM_MOUSEMOVE, wc.MK_LBUTTON, pt)
            sleep(0.025)
        if cancel:
            self.key(wc.VK_ESCAPE)
        self.post(wc.WM_LBUTTONUP, 0, self.point(end, y))
        sleep(0.34)

    def session(self):
        return read(self.profile / "session.json")

    def favorites(self):
        return read(self.profile / "settings.json")["bookmarks"]


@contextmanager
def browser(exe, directory):
    # No DevTools listener, clipboard or user profile is needed for these checks.
    env = dict(os.environ, LOCALAPPDATA=str(directory), APPDATA=str(directory), RUST_LOG="info")
    for key in ("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "WEBVIEW2_USER_DATA_FOLDER"):
        env.pop(key, None)
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = wc.SW_HIDE
    with (directory / "browser.log").open("ab") as log:
        proc = subprocess.Popen([str(exe)], env=env, cwd=directory, startupinfo=startup,
                                stdout=log, stderr=subprocess.STDOUT)
        try:
            ui = Desktop(proc, directory)
            until(lambda: "Nordhavn" in json.dumps(ui.session()), "loaded page titles", 30)
            sleep(0.7)
            yield ui
        finally:
            if proc.poll() is None:
                hwnd = find_window(proc.pid)
                if hwnd:
                    gui.PostMessage(hwnd, wc.WM_CLOSE, 0, 0)
                try:
                    proc.wait(12)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait(10)
                    raise
            if proc.returncode:
                raise RuntimeError(f"Test browser exited with {proc.returncode}. See {directory}")


def seed(directory, site, model, count):
    profile = directory / "Ternlet/Profiles/Default"
    profile.mkdir(parents=True)
    links = ["south", "", "north", "west", "ternlet://favorites"]
    tabs = []
    for i, path in enumerate(links):
        tabs.append(dict(title=f"Waiting {i}", url=path if i == 4 else site + path, pinned=i == 0))
    favorites = [
        dict(title=f"Guide {i + 1}", id=f"guide{i}", onBar=True,
             url=site + ("north" if i == 0 else f"south?i={i}")) for i in range(count)
    ]
    if count:
        favorites.insert(1, dict(id="off", title="Guide 1", url=site + "west?original",
                                 folder="Reading / 東京", onBar=False))
    settings = dict(
        edgeImportDismissed=True, restoreSession=True, darkMode=True, bookmarks=favorites,
        autoUpdate={"autoCheck": False}, agentAttentionSound=False, agentAttentionTaskbar=False,
        approvedOrigins=[site.rstrip("/")], selectedAgent="directApi",
        directApi={"baseUrl": model, "model": "harbour-fixture", "apiKey": ""},
        downloadFolder=str(directory / "downloads"),
    )
    write(profile / "settings.json", settings)
    write(profile / "session.json", {"tabs": tabs, "activeIndex": 1})
    return favorites


def verify_agent(ui, directory, site):
    # GPUI client coordinates at the fixed 1280x720 logical test viewport.
    # The second tab is the working page. Attach the third and leave the
    # fourth unrelated, even though all three URLs have the same origin.
    log = directory / "agent.log"
    conversation = ui.session()["tabs"][1]["conversationId"]
    ui.click(856, 621)
    ui.click(915, 307)  # Attach the Nordhavn tab
    ui.click(949, 569)
    ui.text("Check the harbour")
    ui.click(1243, 621)
    until(lambda: "Turn waiting." in log.read_text(), "the local model request")
    ui.drag(160, 16, 685)
    until(lambda: ui.session()["tabs"][3]["url"] == site, "working tab move")
    assert ui.session()["tabs"][3]["conversationId"] == conversation
    ui.click(382, 16)
    until(lambda: ui.session()["activeIndex"] == 2, "switch to unrelated page")
    assert ui.session()["tabs"][2]["url"] == site + "west"
    for close_x in (277, 709):  # Attached and working pages both need confirmation
        ui.click(close_x, 16)
        ui.key(wc.VK_ESCAPE)
        assert len(ui.session()["tabs"]) == 5
        assert ui.session()["activeIndex"] == 2
    (directory / "release-turn").touch(exist_ok=False)
    until(lambda: '"calls"' in log.read_text(), "two hub results", 30)
    report = json.loads(log.read_text().splitlines()[-1])
    assert report == dict(calls=2, original=True, attachment=True, unrelated=False), report
    assert ui.session()["activeIndex"] == 2
    def completed():
        chat = read(ui.profile / "chats.json")["sessions"].get(conversation, {})
        return chat.get("unread") and "The harbour page stayed attached" in json.dumps(chat)

    until(completed, "the working tab's unread result")
    ui.click(1190, 54)  # Agents
    ui.click(1210, 174)  # Open the completed task
    until(lambda: ui.session()["activeIndex"] == 3, "return to working tab")
    assert ui.session()["tabs"][3]["conversationId"] == conversation
    print("Agent kept its working page and attachment. The unrelated page was excluded.")


def verify_chrome(ui, before, site):
    # This exercises the native search input, including a real key event.
    ui.click(1057, 16)
    ui.text("Vesterbro")
    ui.key(wc.VK_RETURN)
    until(lambda: ui.session()["activeIndex"] == 3, "selection by title")
    order = [t["url"] for t in ui.session()["tabs"]]
    ui.drag(160, 16, 685, cancel=True)
    assert order == [t["url"] for t in ui.session()["tabs"]]
    ui.drag(160, 16, 685)
    until(lambda: ui.session()["tabs"][3]["url"] == site, "reorder")
    assert ui.session()["activeIndex"] == 2
    if len(before) > 4:
        ui.drag(35, 90, 177)
        until(lambda: before != ui.favorites(), "bar reorder")
        after = ui.favorites()
        assert {b["id"]: b for b in after} == {b["id"]: b for b in before}
        assert after[1] == before[1], "the off-bar slot moved"
    # Save the active page and edit it through the star without deleting it.
    ui.click(940, 54)
    until(lambda: len(ui.favorites()) == len(before) + 1, "save")
    saved = ui.favorites()[-1]
    assert saved["onBar"] and saved["url"] == site + "west"
    ui.key(wc.VK_ESCAPE)
    ui.click(940, 54)
    ui.text("A walk in Vesterbro")
    ui.key(wc.VK_RETURN)
    until(lambda: ui.favorites()[-1]["title"] == "A walk in Vesterbro", "edit")
    assert ui.favorites()[-1]["id"] == saved["id"]
    # Tab through address, folder and (if present) the folder chooser.
    # The switch and the following Delete, Cancel and Save must be reachable.
    ui.click(940, 54)
    for _ in range(4 if any(f.get("folder") for f in before) else 3):
        ui.key(wc.VK_TAB)
    ui.key(wc.VK_SPACE)
    for _ in range(3):
        ui.key(wc.VK_TAB)
    ui.key(wc.VK_RETURN)
    until(lambda: ui.favorites()[-1].get("onBar") is False, "keyboard switch and Save")
    assert ui.favorites()[-1]["id"] == saved["id"]
    assert len(ui.favorites()) == len(before) + 1
    # Middle-close an inactive WebView, retaining the selected page.
    ui.click(600, 16, middle=True)
    until(lambda: len(ui.session()["tabs"]) == 4, "inactive close")
    assert ui.session()["activeIndex"] == 2
    assert ui.session()["tabs"][2]["url"] == site + "west"
    print("Tab search, cancel, reorder, star, keyboard edit and middle-close passed.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/release/ternlet.exe")
    parser.add_argument("--bar", type=int, default=50, choices=(0, 5, 10, 11, 50, 350))
    parser.add_argument("--agent", action="store_true", help="Run the Direct API journey")
    args = parser.parse_args()
    exe = args.exe.resolve(strict=True)
    if not exe.is_relative_to(ROOT / "target") or exe.name != "ternlet.exe":
        raise ValueError("Choose a build in this worktree's target folder")
    if not __debug__:
        raise RuntimeError("Run without -O so assertions are active")
    USER.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    parent = ROOT / "reports" / "chrome"
    parent.mkdir(parents=True, exist_ok=True)
    directory = Path(tempfile.mkdtemp(prefix="native-", dir=parent))
    print("Disposable run", directory, flush=True)
    with ExitStack() as stack:
        site = stack.enter_context(server(directory, "fixture"))
        model = stack.enter_context(server(directory, "agent"))
        before = seed(directory, site, model, args.bar)
        with browser(exe, directory) as ui:
            print("DPI", round(ui.scale * 96), "bar", args.bar, flush=True)
            if args.agent:
                verify_agent(ui, directory, site)
            else:
                verify_chrome(ui, before, site)
            favorites = ui.favorites()
            session = ui.session()
        with browser(exe, directory) as ui:
            assert ui.favorites() == favorites
            assert [(t["url"], t["pinned"]) for t in ui.session()["tabs"]] == [
                (t["url"], t["pinned"]) for t in session["tabs"]
            ]
            assert ui.session()["activeIndex"] == session["activeIndex"]
            print("Favorites, ordered pages, pins and selection match after restart.")


if __name__ == "__main__":
    main()
