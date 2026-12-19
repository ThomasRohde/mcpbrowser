"""PID-scoped native driver for a disposable Ternlet profile on Windows.

Use a unique directory name under reports/parallel. All keyboard, mouse and
close messages go directly to the HWND of the copied test binary. Never use
desktop-wide input, an installed browser, or a port from another profile.
"""
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import urllib.request

import psutil
import win32api
import win32con as wc
import win32gui as gui
import win32process as wp

ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
OUT = REPO / 'reports' / 'parallel'
CANVAS = 'https://canvas.ternlet.invalid/'


def read(path):
    # A Windows handle can be temporarily unavailable while Ternlet
    # atomically replaces session.json. Never retry malformed JSON.
    for attempt in range(12):
        try:
            return json.loads(path.read_text(encoding='utf-8-sig'))
        except PermissionError:
            if attempt == 11:
                raise
            time.sleep(.025)


def write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding='utf-8')


def wait(test, seconds=15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = test()
        if result:
            return result
        time.sleep(0.1)
    raise RuntimeError(f'Timed out waiting for {test!r}')


def folder(name):
    if not re.fullmatch(r'[a-zA-Z0-9_-]+', name):
        raise ValueError('Use a simple test instance name')
    root = OUT / name
    if root.resolve().parent != OUT.resolve():
        raise ValueError('Test directory escaped reports/parallel')
    return root


def request(base, action='state'):
    if not re.fullmatch(r'http://127\.0\.0\.1:\d+', base):
        raise ValueError('Expected an isolated fixture')
    method = 'GET' if action == 'state' else 'POST'
    req = urllib.request.Request(base + '/' + action, method=method)
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=4) as response:
        return json.loads(response.read())


def fixture(name):
    root = folder(name)
    root.mkdir(exist_ok=False, parents=True)
    with (root / 'fixture.log').open('wb') as log:
        proc = subprocess.Popen(['node', str(HERE / 'fixture.mjs'), str(root)],
                                cwd=root, creationflags=subprocess.CREATE_NO_WINDOW,
                                stdout=log, stderr=log)
    (root / 'fixture.pid').write_text(str(proc.pid))
    ready = root / 'ready.json'
    wait(ready.is_file)
    return read(ready)


def profile(root):
    base = 'mcpbrowser' if (root / 'mcpbrowser').is_dir() else 'Ternlet'
    return root / base / 'Profiles' / 'Default'


def prepare(name, mock, dark=False, limit=3):
    root = folder(name)
    p = profile(root)
    p.mkdir(parents=True, exist_ok=False)
    if mock == 'empty':
        sites = ['ternlet://newtab', CANVAS]
        url = 'http://127.0.0.1:1/v1'
    else:
        ready = read(folder(mock) / 'ready.json')
        sites = ready['sites'] + [CANVAS]
        url = ready['baseUrl']
        if not all(re.match(r'^http://127\.0\.0\.1:\d+/', address)
                   for address in sites[:-1] + [url]):
            raise ValueError('Only loopback fixtures may be used')
        write(root / 'fixture.json', ready)
    write(p / 'settings.json', {
        'restoreSession': True, 'darkMode': dark, 'edgeImportDismissed': True,
        'selectedAgent': 'directApi', 'directApi': {'baseUrl': url, 'model': 'fixture', 'apiKey': ''},
        'autoUpdate': {'autoCheck': False}, 'approvalTimeoutSecs': 300,
        'autoApproveReadonly': True, 'agentAttentionSound': False,
        'agentAttentionTaskbar': False, 'parallelAgents': {'maxRunning': limit},
        'showBookmarksBar': False,
    })
    write(p / 'session.json', {'activeIndex': 0, 'tabs': [
        {'url': address, 'title': 'Tab ' + str(i+1)} for i, address in enumerate(sites)
    ]})


def start(name, build='debug', scale=None):
    if build not in ('release', 'debug'):
        raise ValueError('Expected a local build')
    root = folder(name)
    assert (profile(root) / 'settings.json').is_file()
    if (root / 'instance.json').exists():
        assert not psutil.pid_exists(read(root / 'instance.json')['pid'])
    exe = root / 'ternlet.exe'
    shutil.copy2(REPO / 'target' / build / exe.name, exe)
    env = os.environ.copy()
    for key in ('OPENAI_API_KEY', 'ANTHROPIC_API_KEY', 'WEBVIEW2_USER_DATA_FOLDER',
                'WEBVIEW2_BROWSER_EXECUTABLE_FOLDER', 'WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER'):
        env.pop(key, None)
    env.update(LOCALAPPDATA=str(root), APPDATA=str(root), RUST_LOG='info', RUST_BACKTRACE='1')
    env['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = (
        '--remote-debugging-port=0 --remote-debugging-address=127.0.0.1 '
        '--host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"')
    if scale == 'logical96':
        # Affects this test process tree only. Verify GetDpiForWindow and
        # record as DPI virtualization, never as a physical monitor change.
        env['__COMPAT_LAYER'] = 'DPIUNAWARE'
    elif scale:
        env['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] += f' --force-device-scale-factor={float(scale)}'
    with (root / 'app.log').open('wb') as log, (root / 'app.err').open('wb') as err:
        proc = subprocess.Popen([str(exe)], cwd=root, env=env, creationflags=subprocess.CREATE_NO_WINDOW,
                                stdout=log, stderr=err)
    write(root / 'instance.json', {'pid': proc.pid, 'started': psutil.Process(proc.pid).create_time()})
    return Window(name).info()


class Window:
    def __init__(self, name):
        self.root = folder(name)
        self.spec = read(self.root / 'instance.json')
        self.pid = self.spec['pid']
        self.process = psutil.Process(self.pid)
        self.hwnd = wait(self.find, 25)

    def verify(self, handle=None):
        if (self.process.create_time() != self.spec['started']
                or Path(self.process.exe()).resolve() != (self.root / 'ternlet.exe').resolve()
                or (handle and wp.GetWindowThreadProcessId(handle)[1] != self.pid)):
            raise RuntimeError('Test process identity changed')

    def find(self):
        self.verify()
        windows = []
        def check(hwnd, _):
            if (wp.GetWindowThreadProcessId(hwnd)[1] == self.pid and
                    gui.GetClassName(hwnd) == 'Zed::Window' and gui.GetWindowText(hwnd) == 'Ternlet'):
                windows.append(hwnd)
        gui.EnumWindows(check, None)
        return windows[0] if len(windows) == 1 else None

    def info(self):
        self.verify(self.hwnd)
        children = self.process.children(recursive=True)
        return {'pid': self.pid, 'hwnd': self.hwnd, 'rect': gui.GetWindowRect(self.hwnd),
                'client': gui.GetClientRect(self.hwnd), 'dpi': ctypes.windll.user32.GetDpiForWindow(self.hwnd),
                'rssMiB': round(self.process.memory_info().rss / 2**20, 1),
                'children': len(children), 'threads': self.process.num_threads(),
                'handles': self.process.num_handles()}

    def post(self, msg, w=0, l=0):
        self.verify(self.hwnd)
        gui.PostMessage(self.hwnd, msg, w, l)

    def point(self, x, y):
        _, _, width, height = gui.GetClientRect(self.hwnd)
        if not (0 <= x < width and 0 <= y < height):
            raise ValueError('Click outside client area')
        return win32api.MAKELONG(x, y)

    def move(self, x, y, down=False):
        self.post(wc.WM_MOUSEMOVE, int(down), self.point(x, y))

    def click(self, x, y):
        self.move(x, y)
        time.sleep(.07)
        self.post(wc.WM_LBUTTONDOWN, wc.MK_LBUTTON, self.point(x, y))
        time.sleep(.06)
        self.post(wc.WM_LBUTTONUP, 0, self.point(x, y))
        time.sleep(.2)

    def right(self, x, y):
        self.move(x, y)
        time.sleep(.08)
        self.post(wc.WM_RBUTTONDOWN, wc.MK_RBUTTON, self.point(x, y))
        time.sleep(.06)
        self.post(wc.WM_RBUTTONUP, 0, self.point(x, y))
        time.sleep(.25)

    def drag(self, x, y, end_x, end_y):
        self.move(x, y)
        time.sleep(.08)
        self.post(wc.WM_LBUTTONDOWN, wc.MK_LBUTTON, self.point(x, y))
        for i in range(1, 13):
            time.sleep(.045)
            self.move(round(x+(end_x-x)*i/12), round(y+(end_y-y)*i/12), down=True)
        self.post(wc.WM_LBUTTONUP, 0, self.point(end_x, end_y))
        time.sleep(.4)

    def screenshot(self, name):
        """Optional Cirro capture of the exact native window we started."""
        self.verify(self.hwnd)
        binary = os.environ.get('TERNLET_TEST_CIRRO')
        if not binary:
            return
        if not re.fullmatch(r'[a-zA-Z0-9_-]+', name):
            raise ValueError('Unsafe screenshot name')
        def capture(*args):
            result = subprocess.run([binary, *args, '--json'], cwd=self.root, timeout=15, check=True,
                                    creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True)
            return json.loads(result.stdout)
        self.move(800, 86)
        time.sleep(.35)
        sources = capture('record', '--list')['sources']
        matches = [it for it in sources if it['kind'] == 'window' and str(it['id']) == str(self.hwnd)
                   and it['name'] == 'Ternlet']
        if len(matches) != 1:
            raise RuntimeError('No unique native test window')
        self.verify(self.hwnd)
        capture('screenshot', '--window', str(self.hwnd), '-o', name + '.png')

    def _fixture_page(self, page):
        """Connect only to a unique synthetic page in this instance's child."""
        from websockets.sync.client import connect
        self.verify(self.hwnd)
        sites = read(self.root / 'fixture.json')['sites']
        if not any(page.startswith(site) for site in sites) and page != CANVAS:
            raise ValueError('Expected a local test page')
        port = int(next(profile(self.root).rglob('DevToolsActivePort')).read_text().splitlines()[0])
        processes = [p for p in self.process.children() if p.name() == 'msedgewebview2.exe']
        if not any(c.laddr.ip == '127.0.0.1' and c.laddr.port == port and c.status == psutil.CONN_LISTEN
                   for p in processes for c in p.net_connections('tcp')):
            raise RuntimeError('The fixture page listener does not belong to this Ternlet process')
        base = f'127.0.0.1:{port}'
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                'http://' + base + '/json/list', timeout=4) as response:
            pages = [p for p in json.load(response) if p['url'] == page and p['type'] == 'page']
        if len(pages) != 1:
            raise ValueError('Test requires one uniquely identified page')
        endpoint = pages[0]['webSocketDebuggerUrl']
        if not endpoint.startswith('ws://' + base + '/devtools/page/'):
            raise ValueError('Unexpected page endpoint')
        return connect(endpoint, proxy=None, open_timeout=4, close_timeout=1)

    def page_command(self, page, method, **params):
        sites = read(self.root / 'fixture.json')['sites']
        if method not in ('Page.reload', 'Page.navigate', 'Runtime.evaluate'):
            raise ValueError('Unsupported page command')
        if method == 'Page.navigate' and params['url'] not in sites:
            raise ValueError('Unexpected destination')
        if method == 'Runtime.evaluate' and params['expression'] != 'document.querySelector("a[href=\'/weekend\']").click()':
            raise ValueError('Expected the local weekend link')
        with self._fixture_page(page) as ws:
            ws.send(json.dumps(dict(id=1, method=method, params=params)))
            for _ in range(12):
                result = json.loads(ws.recv(timeout=4))
                if result.get('id') == 1:
                    if 'error' in result or 'exceptionDetails' in result.get('result', {}):
                        raise RuntimeError(result)
                    return result['result']
        raise RuntimeError('No confirmation from test page')

    def decline_fixture_close(self, page, confirm_close):
        """Install and decline a beforeunload prompt on the test rail page."""
        if page != read(self.root / 'fixture.json')['sites'][0]:
            raise ValueError('Expected the local railway fixture')
        with self._fixture_page(page) as ws:
            def receive(key, value):
                for _ in range(50):
                    event = json.loads(ws.recv(timeout=6))
                    if 'error' in event or 'exceptionDetails' in event.get('result', {}):
                        raise RuntimeError(event)
                    if event.get(key) == value:
                        return event
                raise RuntimeError('Expected a fixture dialog event')

            ws.send(json.dumps(dict(id=1, method='Page.enable')))
            receive('id', 1)
            ws.send(json.dumps(dict(id=2, method='Runtime.evaluate', params=dict(
                userGesture=True,
                expression='window.onbeforeunload = e => {e.preventDefault(); e.returnValue = ""}'))))
            receive('id', 2)
            confirm_close()
            opened = receive('method', 'Page.javascriptDialogOpening')['params']
            assert opened['type'] == 'beforeunload' and opened['url'] == page, opened
            self.verify(self.hwnd)
            ws.send(json.dumps(dict(id=3, method='Page.handleJavaScriptDialog', params={'accept': False})))
            assert receive('method', 'Page.javascriptDialogClosed')['params']['result'] is False
            ws.send(json.dumps(dict(id=4, method='Runtime.evaluate',
                                    params={'expression': 'window.onbeforeunload = null'})))
            receive('id', 4)

    def type(self, text):
        for byte in text.encode('ascii'):
            self.post(wc.WM_CHAR, byte, 1)
        time.sleep(.15)

    def key(self, key):
        vk = getattr(wc, 'VK_' + key.upper())
        code = (win32api.MapVirtualKey(vk, 0) << 16) | 1
        self.post(wc.WM_KEYDOWN, vk, code)
        self.post(wc.WM_KEYUP, vk, code | 0xC0000000)
        time.sleep(.18)

    def tab_menu(self, action, x):
        # Post input only to the verified process. Validate the selected
        # command ID on its owned popup before pressing Enter, since a
        # disabled header and pointer position can change the first item.
        target = {'pin': 5, 'duplicate': 4, 'close-others': 14, 'close': 13}[action]
        self.right(x, 24)

        def own_popup():
            windows = []
            def check(hwnd, _):
                if (wp.GetWindowThreadProcessId(hwnd)[1] == self.pid
                        and gui.GetClassName(hwnd) == '#32768' and gui.IsWindowVisible(hwnd)):
                    windows.append(hwnd)
            gui.EnumWindows(check, None)
            return windows[0] if len(windows) == 1 else None

        try:
            popup = wait(own_popup, 3)
            self.verify(popup)
            menu = gui.SendMessage(popup, 0x01E1, 0, 0)  # MN_GETHMENU
            count = gui.GetMenuItemCount(menu)
            if [gui.GetMenuItemID(menu, i) for i in (0, 1, 3, 4, 5)] != [1, 2, 3, 4, 5]:
                raise RuntimeError('Unexpected tab menu')
            self.key('home')
            for _ in range(count + 1):
                self.verify(popup)
                if any(gui.GetMenuState(menu, i, wc.MF_BYPOSITION) & wc.MF_HILITE
                       and gui.GetMenuItemID(menu, i) == target for i in range(count)):
                    self.key('return')
                    wait(lambda: not own_popup(), 3)
                    return
                self.key('down')
            raise RuntimeError('Could not highlight the test command')
        except BaseException:
            self.key('escape')
            raise

    def resize(self, width, height):
        self.verify(self.hwnd)
        gui.SetWindowPos(self.hwnd, 0, 0, 0, width, height, wc.SWP_NOZORDER | wc.SWP_NOACTIVATE)
        time.sleep(1)

    def close(self):
        self.post(wc.WM_CLOSE)
        self.process.wait(timeout=12)

    def run(self, args):
        for arg in args:
            op, _, val = arg.partition(':')
            if op in ('click', 'move', 'resize', 'right', 'drag'):
                getattr(self, op)(*map(int, val.split(',')))
            elif op in ('key', 'type'):
                getattr(self, op)(val)
            elif op == 'wait':
                time.sleep(float(val))
            elif op == 'close':
                self.close()
            elif op == 'info':
                print(json.dumps(self.info()))
            elif op == 'capture':
                self.screenshot(val)
            elif op == 'control':
                print(json.dumps(request(read(self.root / 'fixture.json')['control'], val)))
            else:
                raise ValueError(op)


if __name__ == '__main__':
    command, name, *args = sys.argv[1:]
    if command == 'fixture':
        print(json.dumps(fixture(name)))
    elif command == 'prepare':
        prepare(name, args[0], 'dark' in args, int(args[2]) if len(args) > 2 else 3)
    elif command == 'start':
        print(json.dumps(start(name, *args)))
    elif command == 'drive':
        Window(name).run(args)
    elif command == 'control':
        print(json.dumps(request(read(folder(name) / 'ready.json')['control'], *args)))
    else:
        raise ValueError(command)
