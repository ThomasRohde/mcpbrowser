"""Black-box Parallel Agents journeys on private loopback fixtures, Windows only.

Run with python -B tests/parallel/journey.py <fresh-name> [parallel] [debug|release].
The window driver sends to a verified test HWND only. Optional screenshots require
TERNLET_TEST_CIRRO. Every scenario gets its own origin ports and empty profile.
"""
import json
import re
import socket
from pathlib import Path
import sys
import time
import uuid

from windows import CANVAS, Window, fixture, folder, prepare, profile, read, request, start, wait, write


class Journey:
    def __init__(self, name, build):
        self.name = name
        self.build = build
        self.root = folder(name)
        self.p = profile(self.root)
        self.fixture = fixture(name + '-sites')
        self.w = None
        self.events = []
        self.evidence = self.root / 'checks.json'

    def note(self, label, **values):
        event = dict(check=label, **values)
        self.events.append(event)
        write(self.evidence, self.events)
        print(json.dumps(event), flush=True)

    def launch(self, dark=False, limit=3, dock=None, same=False, extra=None):
        prepare(self.name, self.name + '-sites', dark=dark, limit=limit)
        session = read(self.p / 'session.json')
        if same:
            session['tabs'][4]['url'] = session['tabs'][0]['url']
        write(self.p / 'session.json', session)
        settings = read(self.p / 'settings.json')
        if dock:
            settings['dock'] = dock
        if extra:
            settings.update(extra)
        write(self.p / 'settings.json', settings)
        self.open()

    def open(self, rail=0):
        start(self.name, self.build)
        self.w = Window(self.name)
        info = self.w.info()
        if info['client'][2:] != (2220, 1380) or info['dpi'] != 144:
            raise RuntimeError(f"Native reference geometry required, got {info}")
        wait(lambda: self.session()['tabs'][rail]['title'] == 'Northline Rail')
        wait(lambda: self.session()['tabs'][3]['title'] == 'Harbor Guide')
        time.sleep(1)
        self.note('ready', **self.w.info())

    def close(self):
        if self.w and self.w.process.is_running():
            children = self.w.process.children(recursive=True)
            self.w.close()
            wait(lambda: not any(child.is_running() for child in children), seconds=20)
            self.note('closed with no children remaining', children=len(children))
        self.w = None

    def shutdown(self):
        try:
            self.close()
        finally:
            request(self.fixture['control'], 'shutdown')

    def session(self):
        return read(self.p / 'session.json')

    def chat(self, index):
        key = self.session()['tabs'][index]['conversationId']
        path = self.p / 'chats.json'
        return read(path)['sessions'].get(key, {}) if path.exists() else {}

    def text(self, index):
        return json.dumps(self.chat(index).get('entries', []))

    def control(self, action='state'):
        return request(self.fixture['control'], action)

    def phase(self, **expected):
        def match():
            state = self.control()['sessions']
            if all(state.get(key, {}).get('phase') == value for key, value in expected.items()):
                return state
        try:
            return wait(match, 20)
        except RuntimeError as err:
            phases = {k: (r['phase'], r.get('reason')) for k, r in self.control()['sessions'].items()}
            raise RuntimeError(f'Wanted {expected}, observed {phases}') from err

    def capture(self, name):
        self.w.screenshot(name)

    def select(self, index):
        self.w.click(142 + index * 282, 24)
        wait(lambda: self.session()['activeIndex'] == index, 5)

    def send(self, index, prompt):
        self.select(index)
        self.w.click(1692, 1145)
        self.w.type(prompt)
        self.w.key('return')

    def overview(self):
        self.w.click(2071, 80)

    def dismiss(self):
        self.w.key('escape')

    def command(self, name):
        self.w.click(1794, 82)
        self.w.type(name)
        time.sleep(.25)
        self.w.key('return')

    def monitor(self, label, interval=1.5):
        proc = self.w.process
        before = proc.cpu_times()
        t = time.monotonic()
        time.sleep(interval)
        after = proc.cpu_times()
        cpu = (after.user + after.system - before.user - before.system) * 100 / (time.monotonic() - t)
        self.note(label, oneCorePercent=round(cpu, 1), **self.w.info())

    def review(self, row, shot):
        self.w.click(2074, 261 + 108*row)
        self.capture(shot)
        self.w.click(1658, 349)

    def packs(self):
        return {p['origin']: p for p in (read(file) for file in
                (self.p / 'tools' / 'sites').glob('*.json')) if 'origin' in p}

    def parallel(self, dark=False):
        self.launch(dark=dark)
        self.monitor('idle before work')
        self.send(0, 'Compare departure times and save a train lookup.')
        self.send(1, 'Summarize the shore survey and save the findings tool.')
        self.send(2, 'Review milestones and build a project status tool.')
        state = self.phase(A='waiting', B='waiting', C='waiting')
        assert self.control()['maxWaiting'] == 3
        assert {s['tabId'] for s in state.values()} == {1, 2, 3}
        for s in state.values():
            assert s['checks'] == dict(page=True, dom=True, screenshot=True)
            assert s['screenshot']['tabId'] == s['tabId']
        self.note('three overlapping reads, inspections and captures', runs=state)
        self.send(4, 'Find plants for a shady garden and save a plant lookup.')
        self.select(3)
        self.w.click(1692, 1145)
        self.w.type('Plan my weekend')
        self.monitor('three held plus one queued')
        assert 'E' not in self.control()['sessions']
        self.overview()
        self.capture('01-queue')
        self.dismiss()
        # Click an actual page link in the verified test WebView2, not the web
        # view belonging to whichever application is in the foreground.
        site = self.fixture['sites'][3]
        self.w.page_command(site, 'Runtime.evaluate',
                            expression='document.querySelector("a[href=\'/weekend\']").click()')
        wait(lambda: self.session()['tabs'][3]['url'] == site + 'weekend')
        self.w.click(1770, 1145)
        self.w.key('end')
        self.control('release/A')
        self.phase(A='saving', B='waiting', C='waiting', E='waiting')
        self.control('release/B')
        self.phase(A='saving', B='saving', C='waiting', E='waiting')
        time.sleep(.5)
        self.w.type(' near the harbor')
        assert self.session()['activeIndex'] == 3
        wait(lambda: self.chat(3).get('draft') == 'Plan my weekend near the harbor')
        self.note('same editor kept focus through two reviews and FIFO admission')
        self.overview()
        self.capture('02-reviews')
        # B and A are waiting for approvals, E is newly running, C is last.
        self.w.click(2149, 585)
        self.phase(A='saving', B='saving', C='cancelled', E='waiting')
        self.review(1, '03-review-a')
        self.phase(A='completed', B='saving', C='cancelled', E='waiting')
        assert self.session()['activeIndex'] == 0
        assert set(self.packs()) == {self.fixture['sites'][0][:-1]}
        self.note('stopped only C and approved only A')
        self.overview()
        self.capture('04-completed')
        self.review(0, '05-review-b')
        state = self.phase(A='completed', B='completed', C='cancelled', E='waiting')
        for k in 'AB':
            assert all(state[k]['checks'].values()) and state[k]['checks']['tool']
        packs = self.packs()
        assert len(packs) == 2
        for i in [0, 1]:
            pack = packs[self.fixture['sites'][i][:-1]]
            assert [tool['name'] for tool in pack['tools']] == ['read_' + 'ab'[i]]
        wait(lambda: 'NL-208' in self.text(0) and 'TJ-042' in self.text(1))
        assert 'TJ-042' not in self.text(0) and 'NL-208' not in self.text(1)
        self.note('both tools saved and executed in origin-specific packs', origins=list(packs))
        self.select(5)
        self.capture('06-canvas')
        self.phase(E='waiting')
        self.select(3)
        self.control('release/E')
        self.phase(E='saving')
        time.sleep(.6)
        self.overview()
        self.capture('07-before-restart')
        self.dismiss()
        original = [row['conversationId'] for row in self.session()['tabs']]
        before = self.control()['runs']
        self.close()
        self.open()
        assert [row['conversationId'] for row in self.session()['tabs']] == original
        assert self.chat(3)['draft'] == 'Plan my weekend near the harbor'
        assert self.chat(4)['interrupted'] and self.chat(2)['cancelled']
        assert 'NL-208' in self.text(0) and 'TJ-042' in self.text(1)
        self.overview()
        self.capture('08-restored')
        assert self.control()['runs'] == before
        assert len(self.packs()) == 2
        self.dismiss()
        self.select(4)
        self.capture('09-interrupted')
        self.note('stable associations, stopped tasks, draft and interrupted approval restored without resuming')
        self.monitor('idle after restart')

    def dark(self):
        self.parallel(True)

    def lifecycle(self):
        self.launch(limit=2)
        self.send(0, 'First active task [A:hold]')
        self.send(1, 'Second active task [B:hold]')
        self.phase(A='waiting', B='waiting')
        self.send(2, 'First queued task [C:hold]')
        self.send(4, 'Last queued task [E:hold]')
        self.select(3)
        self.overview()
        self.capture('01-two-queued')
        assert set(self.control()['sessions']) == {'A', 'B'}
        # Queued items must be in FIFO order in the overview.
        self.w.click(2149, 585)
        wait(lambda: self.chat(4).get('cancelled') or self.chat(2).get('cancelled'))
        assert self.chat(4).get('cancelled'), 'Overview did not display the FIFO order'
        assert self.chat(4)['draft'] == 'Last queued task [E:hold]'
        self.w.click(2080, 650)
        self.capture('02-confirm')
        self.phase(A='waiting', B='waiting')
        self.w.click(2084, 650)
        self.phase(A='waiting', B='waiting')
        self.w.click(2080, 650)
        self.w.click(1932, 650)
        self.capture('03-stopped')
        self.phase(A='cancelled', B='cancelled')
        assert set(self.control()['sessions']) == {'A', 'B'}
        wait(lambda: all(self.chat(i).get('cancelled') for i in [0, 1, 2, 4]))
        assert self.chat(2)['draft'] == 'First queued task [C:hold]'
        assert 'First active task' in self.text(0)
        self.note('one queued stop, keep-running and confirmed stop-all preserved every draft and sent no queued prompts')
        self.dismiss()
        self.control('reset/all')
        self.send(3, 'Review and close this active tab [D:hold]')
        self.phase(D='waiting')
        self.w.click(1169, 24)
        self.capture('04-close-warning')
        self.w.key('return')  # Cancel has focus by default.
        assert len(self.session()['tabs']) == 6 and self.control()['waiting'] == ['D']
        self.w.click(1169, 24)
        self.w.key('right')
        self.w.key('return')
        self.phase(D='cancelled')
        wait(lambda: len(self.session()['tabs']) == 5)
        wait(lambda: 'Review and close this active tab' in json.dumps(read(self.p / 'chats.json')['history']))
        self.note('confirmed active tab closure cancelled and archived just that task')
        self.capture('05-closed')
        self.command('Reopen closed tab')
        wait(lambda: len(self.session()['tabs']) == 6, 6)
        last = self.session()['activeIndex']
        wait(lambda: 'Review and close this active tab' in self.text(last))
        assert self.chat(last)['cancelled']
        assert len(self.control()['runs']) == 1
        self.capture('06-reopened')
        self.note('reopened the archived conversation without relaunching the operation')

    def protected(self):
        self.launch(limit=1)
        self.send(0, 'Stay with the rail page [A:hold]')
        self.phase(A='waiting')
        self.send(1, 'Run when a slot is free [B:hold]')
        self.select(0)
        before = self.session()['tabs']

        def confirm():
            self.w.key('right')
            self.w.key('return')

        self.w.click(317, 24)
        self.w.decline_fixture_close(self.fixture['sites'][0], confirm)
        self.capture('01-kept')
        assert self.session()['tabs'] == before
        assert self.control()['waiting'] == ['A']
        assert len(self.control()['runs']) == 1
        self.note('declining the page prompt kept the working turn alive and the second task queued')
        self.select(3)
        self.w.tab_menu('close-others', 1010)
        self.capture('02-bulk')
        confirm()
        wait(lambda: len(self.session()['tabs']) == 3)
        assert self.session()['tabs'] == [before[i] for i in [0, 1, 3]]
        assert self.session()['activeIndex'] == 2
        assert self.control()['waiting'] == ['A']
        self.control('release/A')
        self.phase(A='completed', B='waiting')
        self.control('release/B')
        self.phase(B='completed')
        wait(lambda: 'NL-208' in self.text(0) and 'TJ-042' in self.text(1))
        assert self.session()['activeIndex'] == 2
        self.overview()
        self.capture('03-finished')
        self.note('bulk close retained the active and queued pages and both completed in order')

    def history(self):
        self.launch()
        self.send(0, 'ArchiveRailProof [A:quick]')
        self.phase(A='completed')
        wait(lambda: 'NL-208' in self.text(0))
        self.send(1, 'Keep the journal going [B:hold]')
        self.phase(B='waiting')
        self.select(0)
        self.command('New Agent Chat')
        wait(lambda: not self.chat(0).get('entries'))
        self.phase(B='waiting')
        self.w.click(1692, 1145)
        self.w.type('Only in the new chat')
        wait(lambda: self.chat(0).get('draft') == 'Only in the new chat')
        self.select(3)
        self.w.click(1692, 1145)
        self.w.type('Save this harbor draft')
        wait(lambda: self.chat(3).get('draft') == 'Save this harbor draft')
        self.command('ArchiveRailProof')
        wait(lambda: 'NL-208' in self.text(3))
        self.capture('01-deliberate-restore')
        assert len(self.control()['runs']) == 2
        assert 'Save this harbor draft' in json.dumps(read(self.p / 'chats.json')['history'])
        self.send(3, 'Check the harbor page [D:quick]')
        state = self.phase(D='completed', B='waiting')
        assert state['D']['tabId'] == 4
        assert 'A' not in state['D']['contextMarkers'], state['D']
        self.control('release/B')
        self.phase(B='completed')
        wait(lambda: 'HG-025' in self.text(3) and 'TJ-042' in self.text(1))
        self.capture('02-current-site')
        self.close()
        assert self.chat(0)['draft'] == 'Only in the new chat'
        assert 'NL-208' in self.text(3)
        assert not self.chat(0).get('entries')
        assert 'NL-208' not in self.text(1) and 'HG-025' not in self.text(1)
        self.note('new chat, deliberate history restore, archived destination draft and no cross-site provider replay')

    def duplicate(self):
        self.launch()
        self.send(1, 'Keep this survey approval in the original tab [B]')
        self.phase(B='waiting')
        self.control('release/B')
        self.phase(B='saving')
        wait(lambda: 'Keep this survey' in self.text(1))
        original = self.session()['tabs'][1]['conversationId']

        try:
            self.w.tab_menu('duplicate', 425)
            wait(lambda: len(self.session()['tabs']) == 7, 4)
            assert self.session()['activeIndex'] == 2  # Immediately right of the original
            duplicate = self.session()['tabs'][2]
            assert duplicate['url'] == self.session()['tabs'][1]['url']
            assert duplicate['conversationId'] != original
            assert not self.chat(2).get('entries')
            assert not self.chat(2).get('draft')
            self.w.click(1692, 1145)
            self.w.type('Only on the duplicate')
            wait(lambda: self.chat(2).get('draft') == 'Only on the duplicate')
            assert not self.chat(2)['interrupted']
            self.capture('01-new-conversation')
            self.w.tab_menu('pin', 650)
            wait(lambda: self.session()['tabs'][0].get('pinned'), 4)
            assert self.session()['tabs'][0]['conversationId'] == duplicate['conversationId']
            assert self.session()['tabs'][2]['conversationId'] == original
            self.phase(B='saving')
            self.overview()
            self.capture('02-reordered')
            self.review(0, '03-original-review')
            self.phase(B='completed')
            assert self.session()['activeIndex'] == 2
            assert len(self.control()['runs']) == 1
            self.close()
            assert 'TJ-042' in self.text(2) and 'TJ-042' not in self.text(0)
            assert self.chat(0)['draft'] == 'Only on the duplicate'
            self.note('duplicate inherited no approval, original retained the review after pinning reordered the tabs')
        finally:
            if self.w and self.w.process.is_running():
                self.w.key('escape')

    def sharing(self):
        self.launch(same=True)
        assert self.session()['tabs'][0]['url'] == self.session()['tabs'][4]['url']
        self.send(0, 'Save the original departure lookup [A]')
        self.send(4, 'Save another version from the header [E:same]')
        self.phase(A='waiting', E='waiting')
        self.control('release/all')
        self.phase(A='saving', E='saving')
        time.sleep(.5)
        self.select(0)
        self.capture('01-original')
        self.w.click(1658, 349)
        self.phase(A='completed', E='saving')
        self.select(4)
        self.capture('02-conflicting')
        self.w.click(1658, 349)
        state = self.phase(A='completed', E='rejected')
        assert state['E']['reason'] == 'conflict'
        packs = self.packs()
        assert len(packs) == 1
        assert 'dataset.record' in next(iter(packs.values()))['tools'][0]['code']
        self.capture('03-conflict-protected')
        self.w.click(1692, 1145)
        self.w.type('Duplicate URL draft E')
        self.select(0)
        self.w.click(1692, 1145)
        self.w.type('Duplicate URL draft A')
        self.close()
        self.open()
        assert self.chat(0)['draft'] == 'Duplicate URL draft A'
        assert self.chat(4)['draft'] == 'Duplicate URL draft E'
        assert 'another version' not in self.text(0)
        assert 'original departure lookup' not in self.text(4)
        self.note('concurrent same-name save rejected, correct code retained and duplicate URL conversations restored separately')

    def blocked(self):
        self.launch(limit=1)
        self.send(0, 'Check the first train and prepare a tool [A]')
        self.send(1, 'Hold the next slot [B:hold]')
        self.send(2, 'Run third in line [C:quick]')
        self.phase(A='waiting')
        assert list(self.control()['sessions']) == ['A']
        self.control('release/A')
        self.phase(A='saving', B='waiting')
        self.select(0)
        self.w.click(1658, 349)
        self.overview()
        self.capture('01-wait-to-resume')
        assert self.control()['waiting'] == ['B'] and not self.packs()
        assert 'C' not in self.control()['sessions']
        self.control('release/B')
        state = self.phase(A='completed', B='completed', C='completed')
        assert state['C']['finishedAt'] <= state['A']['finishedAt']
        assert self.control()['maxWaiting'] == 1
        self.note('one-slot FIFO started B during A review, then C before resuming the approved A', runs=state)
        self.dismiss()
        self.send(4, 'Simulate a rate limit [E:fail]')
        self.phase(E='failed')
        wait(lambda: self.chat(4).get('failed'))
        self.control('recover/E')
        self.overview()
        self.capture('02-rate-limit')
        self.w.click(2051, 261)
        self.phase(E='completed')
        wait(lambda: not self.chat(4).get('failed'))
        self.note('429 isolated and recovered with explicit retry')

    def many(self):
        prepare(self.name, self.name + '-sites')
        session = self.session()
        # A dozen saved tasks. Several tabs intentionally share a URL.
        session['tabs'].extend([dict(t) for t in session['tabs'][:5]])
        session['tabs'].append(dict(session['tabs'][0]))
        chats = {}
        for i, tab in enumerate(session['tabs']):
            tab['conversationId'] = key = str(uuid.uuid4())
            prompt = f"Read item {i + 1} and summarize its publication date."
            chats[key] = dict(agent='directApi', lastActive=100-i, lastPrompt=prompt,
                              draft=f'Draft number {i+1}', directModel=f'fixture-{i+1}',
                              entries=[{'User': {'id': i+1, 'text': prompt}}])
            # The first and last tabs share a provider and URL, but no menu state.
            # Offline catalogs exercise the real session restore path without
            # launching a provider, submitting a prompt or requiring a sign-in.
            if i in (0, 11):
                def menu(role, selected, choices):
                    return dict(configId=role, label=role, role=role, isMode=False,
                                currentId=selected, choices=[dict(id=v, name=v) for v in choices])
                chats[key].update(agent='openAiCodex', pickers=[
                    menu('Model', 'Atlas' if i == 0 else 'Metro', ['Atlas', 'Metro']),
                    menu('ThinkingLevel', 'Low' if i == 0 else 'High', ['Low', 'High'])])
        write(self.p / 'session.json', session)
        write(self.p / 'chats.json', dict(sessions=chats, history=[]))
        self.open()
        self.capture('00-first-tab')
        self.overview()
        self.w.key('end')
        self.capture('01-end')
        self.w.key('return')
        wait(lambda: self.session()['activeIndex'] == 11)
        self.capture('02-last-tab')
        self.overview()
        self.w.key('home')
        self.w.key('return')
        wait(lambda: self.session()['activeIndex'] == 0)
        self.close()
        assert not self.control()['runs']
        for i in range(12):
            assert self.chat(i)['draft'] == f'Draft number {i+1}'
            assert self.chat(i)['directModel'] == f'fixture-{i+1}'
        for i, choices in [(0, ['Atlas', 'Low']), (11, ['Metro', 'High'])]:
            assert self.chat(i)['agent'] == 'openAiCodex'
            assert [v['currentId'] for v in self.chat(i)['pickers']] == choices
        self.note('12 restored tasks, distinct models and efforts, Home and End reached both extremes, zero fixture calls')

    def external(self):
        self.launch()
        self.send(1, 'Keep the journal task running [B:hold]')
        self.phase(B='waiting')
        self.select(3)
        # Match the public MCP listener to the exact disposable process.
        # The private, per-turn sockets are never discovered or used here.
        self.w.verify(self.w.hwnd)
        log = (self.root / 'app.log').read_text('utf8', errors='replace')
        port = int(re.search(r'stdio-bridge tcp://127\.0\.0\.1:(\d+)', log)[1])
        assert any(c.status == 'LISTEN' and c.laddr == ('127.0.0.1', port)
                   for c in self.w.process.net_connections(kind='tcp'))
        with socket.create_connection(('127.0.0.1', port), 5) as conn, conn.makefile('rb') as stream:
            def send(method, params, key=None):
                data = dict(jsonrpc='2.0', method=method, params=params)
                if key is not None:
                    data['id'] = key
                conn.sendall((json.dumps(data) + '\n').encode())

            def receive(key):
                while True:
                    message = json.loads(stream.readline())
                    if 'id' in message:
                        assert message['id'] == key and 'error' not in message, message
                        return message['result']

            send('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                     clientInfo=dict(name='external-review-test', version='1')), 1)
            receive(1)
            send('notifications/initialized', {})
            tool = dict(name='external_title', description='Read this test page title.',
                        inputSchema=dict(type='object', properties={}),
                        annotations=dict(readOnlyHint=True), code='return document.title;')
            send('tools/call', dict(name='browser_save_custom_tools',
                                   arguments=dict(tabId=1, tools=[tool])), 2)
            unavailable = receive(2)
            assert 'Active Tab Only' in str(unavailable), unavailable
            self.select(0)
            send('tools/call', dict(name='browser_save_custom_tools',
                                   arguments=dict(tabId=1, tools=[tool])), 3)
            time.sleep(.5)
            self.select(3)
            time.sleep(.5)
            assert self.session()['activeIndex'] == 3
            self.overview()
            self.capture('01-external')
            self.w.click(2124, 202)
            wait(lambda: self.session()['activeIndex'] == 0, 3)
            self.capture('02-reject')
            self.w.click(1805, 349)
            denied = receive(3)
            assert denied.get('isError') and 'declined' in str(denied), denied
            assert not self.packs()
            self.phase(B='waiting')
            self.control('release/B')
            self.phase(B='completed')
            wait(lambda: 'Tidepool Journal' in self.text(1))
            self.overview()
            self.capture('03-after')
            assert 'external_title' not in self.text(1)
            self.note('External review stayed separate. Reject reached only the external client, B finished normally.')

    def idle(self):
        self.launch(extra={'parallelAgents': {'maxRunning': 1, 'idleMinutes': 1}})
        self.send(0, 'First message for the rail chat [A:quick]')
        self.phase(A='completed')
        self.w.click(1692, 1145)
        self.w.type('Second message for the rail chat [B:quick]')
        self.capture('01-live')
        # Setting the minimum idle interval exercises the real wall clock.
        self.monitor('connected then idle for 63 seconds', 63)
        self.capture('02-offline')
        assert len(self.control()['runs']) == 1
        self.w.click(1692, 1145)
        self.w.key('return')
        state = self.phase(B='completed')
        assert 'A' in state['B']['contextMarkers'], state['B']
        # The provider finishes before GPUI receives the reply and before
        # the asynchronous writer publishes the next complete snapshot.
        wait(lambda: 'Tidepool Journal' in self.text(0))
        self.capture('03-reconnected')
        assert 'First message' in self.text(0)
        assert 'Second message' in self.text(0)
        self.note('manual send after idle disconnect reused the transcript and draft')

    def migration(self):
        # Upgrades must prefer an existing legacy profile over a fresh one.
        (self.root / 'mcpbrowser').mkdir(parents=True, exist_ok=False)
        self.p = profile(self.root)
        prepare(self.name, self.name + '-sites')
        session = self.session()
        session['tabs'][0]['pinned'] = True
        session['tabs'].insert(2, {'missingUrl': True})
        write(self.p / 'session.json', session)
        write(self.p / 'chats.json', {
            'activeEntries': [{'User': {'id': 87, 'text': 'Unassociated notes'}}],
            'history': [{'id': 12, 'title': 'Archive one', 'agent': 'openAiCodex',
                         'entries': [{'Assistant': {'id': 86, 'text': 'Historical message',
                                                    'prompt_text': None, 'created_at': '15:31'}}]},
                        {'id': 'bad', 'title': 'Keep damaged source in backup'}]})
        originals = {f: (self.p / f).read_bytes() for f in ['session.json', 'chats.json']}
        self.open()
        assert self.session()['tabs'][0]['pinned']
        assert len(self.session()['tabs']) == 6 and not (self.root / 'Ternlet').exists()
        self.w.click(1692, 1145)
        self.w.type('Draft from this device')
        self.close()
        for f, data in originals.items():
            assert (self.p / (f + '.bak')).read_bytes() == data
        migrated = read(self.p / 'chats.json')
        assert len(migrated['history']) == 2
        for message in ['Unassociated notes', 'Historical message']:
            assert message in json.dumps(migrated['history'])
            assert message not in json.dumps(migrated['sessions'])
        # Change the order and remove the pin while the process is stopped.
        session = self.session()
        moved = session['tabs'].pop(0)
        moved['pinned'] = False
        session['tabs'].insert(1, moved)
        session['activeIndex'] = 1
        write(self.p / 'session.json', session)
        self.open(rail=1)
        assert self.chat(1)['draft'] == 'Draft from this device'
        assert not self.chat(0).get('draft')
        self.capture('01-unpinned-restored')
        self.close()
        assert len(read(self.p / 'chats.json')['history']) == 2
        for f, data in originals.items():
            assert (self.p / (f + '.bak')).read_bytes() == data
        self.note('legacy root, byte-exact backups, damaged rows, unassociated chat, pin and reorder passed')

    def private(self):
        self.launch()
        self.send(0, 'Regular rail prompt [A:hold]')
        self.phase(A='waiting')
        self.command('New InPrivate Tab')
        time.sleep(1)
        self.w.click(1692, 1145)
        self.w.type('Ephemeral message [B:quick]')
        self.w.key('return')
        state = self.phase(A='waiting', B='completed')
        assert state['B']['tabId'] is None
        self.w.click(1692, 1145)
        self.w.type('Ephemeral draft')
        self.capture('01-private')
        self.select(2)
        self.overview()
        self.capture('02-regular')
        self.dismiss()
        self.control('release/A')
        self.phase(A='completed')
        self.close()
        assert len(self.session()['tabs']) == 6
        for name in ['chats.json', 'session.json', 'history.json', 'settings.json']:
            path = self.p / name
            if path.exists():
                assert 'Ephemeral' not in json.dumps(read(path))
        assert 'Regular rail prompt' in self.text(0)
        self.note('no private target in prompt and no private draft, messages or tab in durable profile')

    def canvas(self):
        self.launch()
        self.send(0, 'Hold this train lookup [A:hold]')
        self.send(5, 'Create a start page and propose a Copenhagen heading [E:canvas]')
        self.phase(A='waiting', E='waiting')
        self.select(3)
        self.w.click(1692, 1145)
        self.w.type('Find a quiet weekend')
        self.control('release/E')
        self.phase(A='waiting', E='creating')
        assert self.session()['activeIndex'] == 3
        wait(lambda: self.chat(3).get('draft') == 'Find a quiet weekend')
        self.overview()
        self.capture('01-canvas-background')
        self.review(0, '02-canvas-create')
        assert self.session()['activeIndex'] == 5
        self.phase(A='waiting', E='validating')
        self.capture('03-canvas-validation')
        self.w.click(1658, 349)
        self.phase(A='waiting', E='proposing')
        self.capture('04-canvas-review')
        self.w.click(1658, 349)
        state = self.phase(A='waiting', E='completed')
        assert state['E']['checks'] == dict(privateTasks=True, proposed=True, pending=True)
        self.capture('05-canvas-proposal')
        assert 'Copenhagen' not in self.text(0)
        self.control('release/A')
        self.phase(A='completed', E='completed')
        self.note('Canvas discovery scoped to its agent, validated proposal pending while another task ran', run=state['E'])

    def compact(self):
        self.launch()
        self.send(0, 'Check the train [A:quick]')
        self.phase(A='completed')
        self.send(1, 'Check the survey [B:hold]')
        self.phase(B='waiting')
        self.select(3)
        self.w.resize(1450, 980)
        self.w.drag(742, 436, 940, 436)
        self.w.click(1326, 82)
        self.capture('01-narrow')
        self.w.key('down')
        self.w.key('down')
        self.w.key('return')
        wait(lambda: self.session()['activeIndex'] == 0)
        self.w.click(1400, 898)
        self.w.click(985, 365)
        self.w.click(978, 433)
        self.w.click(994, 562)
        self.capture('02-settings')
        self.w.click(989, 662)
        self.w.click(996, 816)
        self.w.click(1392, 289)
        settings = read(self.p / 'settings.json')
        assert settings['parallelAgents']['maxRunning'] == 1
        assert settings['parallelAgents']['idleMinutes'] == 1
        assert 318 < settings['dock']['width'] < 330
        self.control('release/B')
        self.phase(B='completed')
        self.note('narrow keyboard selection, dock drag and limit change while running', dock=settings['dock'],
                  parallel=settings['parallelAgents'])

    def navigation(self):
        self.launch(limit=2)
        sites = self.fixture['sites']
        self.send(0, 'Hold across a navigation [A:hold]')
        self.send(1, 'Prepare a change and wait for review [B]')
        self.phase(A='waiting', B='waiting')
        self.send(2, 'Use the freed slot [C:hold]')
        self.select(3)
        assert 'C' not in self.control()['sessions']
        self.w.page_command(sites[0], 'Page.navigate', url=sites[4])
        wait(lambda: self.session()['tabs'][0]['url'] == sites[4])
        self.phase(A='waiting', B='waiting', C='waiting')
        assert self.session()['activeIndex'] == 3
        self.control('release/B')
        self.phase(B='saving')
        time.sleep(.6)
        self.overview()
        self.capture('01-paused-and-review')
        self.dismiss()
        self.select(0)
        self.capture('02-paused')
        self.select(1)
        self.capture('03-before-reload')
        self.w.page_command(sites[1], 'Page.reload')
        self.phase(B='rejected')
        assert not self.packs()
        self.capture('04-after-reload')
        self.note('navigation parked A with no focus change and a reload retired B approval without a save')
        self.select(0)
        self.capture('05-review-new-scope')
        self.w.click(2165, 1233)
        self.phase(A='cancelled', C='waiting')
        self.control('release/C')
        self.phase(C='completed')
        assert not self.packs()
        self.note('cancelling the paused session left C live')


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Assertions must be enabled')
    name, *args = sys.argv[1:]
    scenario = args[0] if args else 'parallel'
    if scenario not in ('parallel', 'dark', 'lifecycle', 'protected', 'sharing', 'blocked', 'navigation',
                        'compact', 'canvas', 'migration', 'private', 'many', 'idle', 'external', 'duplicate', 'history'):
        raise ValueError(scenario)
    journey = Journey(name, args[1] if len(args) > 1 else 'debug')
    try:
        try:
            getattr(journey, scenario)()
        except BaseException:
            if journey.w and journey.w.process.is_running():
                journey.capture('failure')
                journey.note('failure', runs=journey.control()['runs'])
            raise
    finally:
        journey.shutdown()
    journey.note('PASS', scenario=scenario)
