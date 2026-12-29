"""Contract tests for the host VM bundle and returned native evidence."""
from contextlib import contextmanager, redirect_stderr
import copy
import hashlib
import io
import json
import os
from pathlib import Path
from tooling_test_paths import REPOSITORY_ROOT, SCRIPT_ROOT
import shutil
import stat
import subprocess
import tempfile
import struct
from types import SimpleNamespace
import unittest
from unittest import mock
import zlib

from controller_cleanup_fixture import clean_controller_cleanup, clean_controller_cleanup_v3_protected
from darkrenamer_tooling.vm import launcher as vm


class VmRunnerTests(unittest.TestCase):
    @staticmethod
    def virtual_execution_output(count=100, iteration=1):
        common = ('schema_version=1,media=virtual,evidence_class=virtual-execution,'
                  'scope=vm-durable,source_sha=' + 'a' * 40 +
                  f',count={count},topology=same-parent,variant=baseline,'
                  f'iteration={iteration},recorded={str(iteration != 0).lower()}')
        started = 'darkrenamer_benchmark_virtual_v1,status=started,' + common
        completed = (
            'darkrenamer_benchmark_virtual_v1,status=completed,' + common +
            ',instrumentation_revision=vm-durable-v1,setup_us=1000,planning_us=2000,'
            'preflight_us=3000,execution_us=4000,verification_us=5000,cleanup_us=6000,'
            f'attempted_files={count},successful_files={count},failed_files=0,'
            f'verified_files={count},backend_rename_calls={count},backend_rename_us=700,'
            f'journal_begin_calls=1,journal_begin_us=10,journal_prepared_calls={count},'
            f'journal_prepared_us=800,journal_completed_calls={count},'
            'journal_completed_us=900,journal_not_applied_calls=0,journal_not_applied_us=0,'
            'journal_terminal_calls=1,journal_terminal_us=10,'
            'journal_removed=true,fixture_removed=true')
        return started + '\n' + completed + '\n'

    @staticmethod
    def png_bytes(width=64, height=48):
        def chunk(kind, data):
            return struct.pack('>I', len(data)) + kind + data + struct.pack(
                '>I', zlib.crc32(kind + data) & 0xffffffff)
        pixels = b''.join(b'\x00' + b'\x40\x80\xc0' * width for _ in range(height))
        return (b'\x89PNG\r\n\x1a\n' +
                chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)) +
                chunk(b'IDAT', zlib.compress(pixels)) + chunk(b'IEND', b''))

    def language_capture(self, name, width=64, height=48):
        data = self.png_bytes(width, height)
        return dict(self.artifact(name, data), bytes=len(data), width=width, height=height)

    @staticmethod
    def foreground_observation(label, pid, hwnd, session, window_class):
        observed = {'hwnd': hwnd, 'process_id': pid, 'session_id': session,
                    'window_class': window_class}
        return {'label': label, 'target_hwnd': hwnd, 'initial': copy.deepcopy(observed),
                'uia_set_focus': 'not_attempted', 'set_foreground_window': None,
                'final': copy.deepcopy(observed), 'capture_complete': copy.deepcopy(observed),
                'capture_change': None}

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.test = dict(self.artifact('darknamer_app-0123456789abcdef.exe', b'test executable'),
                         name='darknamer_app')
        self.app = self.artifact('DarkReNamer.exe', b'app executable')
        stdout = self.output_artifact('tests.stdout.log', b'test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s\n')
        stderr = self.output_artifact('tests.stderr.log', b'')
        screenshot = self.artifact('main-workbench.png', b'\x89PNG\r\n\x1a\nfixture')
        preview_screenshot = dict(self.artifact('rename-preview.png', b'\x89PNG\r\n\x1a\npreview'), width=900, height=700)
        confirmation_screenshot = dict(self.artifact('apply-confirmation.png', b'\x89PNG\r\n\x1a\nconfirmation'), width=500, height=300)
        self.manifest = {'schema_version': 1, 'source_sha': 'a' * 40, 'source_state': 'clean', 'target': vm.TARGET, 'test_binaries': [self.test], 'application': self.app}
        (self.root / 'bundle.json').write_text(json.dumps(self.manifest))
        self.result = dict(self.manifest)
        flow = {
            'status': 'passed',
            'scope': 'production-file-add-prefix-cancel-confirm',
            'application_file': self.app['file'],
            'application_sha256': self.app['sha256'],
            'process_id': 123, 'session_id': 2, 'window_handle': 456,
            'process_start_time_utc_ticks': '638974000000000000',
            'prefix_prompt_hwnd': 789,
            'source_name': 'vm-flow-source.txt',
            'preview_name': 'vm-confirmed-vm-flow-source.txt',
            'before_content_sha256': 'c' * 64,
            'after_content_sha256': 'c' * 64,
            'before_file_identity_sha256': 'e' * 64,
            'after_file_identity_sha256': 'e' * 64,
            'cancellation_source_present': True,
            'cancellation_destination_present': False,
            'confirmed_source_present': False,
            'confirmed_destination_present': True,
            'journal_residue_count': 0,
            'localized_confirmation': {'title': 'DarkReNamer - 안전한 적용 확인',
                                       'question': '계획된 파일 변경을 적용하시겠습니까?',
                                       'no_overwrite': '기존 파일을 덮어쓰지 않습니다.',
                                       'bounds': {'width': 500, 'height': 300}},
            'occupied_destination': {'title': 'DarkReNamer - 적용 차단',
                                     'reason': '대상 이름이 이미 사용 중입니다.',
                                     'bounds': {'width': 500, 'height': 300},
                                     'ok_control': {'selection_contract': 'sole-native-messagebox-button',
                                                    'native_button_count': 1,
                                                    'automation_id': 'provider-specific',
                                                    'native_control_id': 2,
                                                    'native_parent_bound': True,
                                                    'native_class': 'Button',
                                                    'enabled': True},
                                     'source_unchanged': True,
                                     'destination_unchanged': True,
                                     'source_before_sha256': 'c' * 64,
                                     'source_after_sha256': 'c' * 64,
                                     'source_before_file_identity_sha256': 'e' * 64,
                                     'source_after_file_identity_sha256': 'e' * 64,
                                     'destination_before_sha256': 'd' * 64,
                                     'destination_after_sha256': 'd' * 64,
                                     'destination_before_file_identity_sha256': 'f' * 64,
                                     'destination_after_file_identity_sha256': 'f' * 64,
                                     'journal_residue_count': 0},
            'prefix_prompt_capture': self.language_capture('ko-prefix-prompt.png'),
            'foreground_observations': [
                self.foreground_observation('prefix prompt', 123, 789, 2, 'DarkReNamerInputWindow'),
                self.foreground_observation('production rename preview', 123, 456, 2, 'DarkReNamerWindow'),
                self.foreground_observation('apply confirmation dialog', 123, 790, 2, '#32770'),
            ],
            'screenshots': [preview_screenshot, confirmation_screenshot],
            'diagnostic': None,
            'failure_reason': None,
        }
        gui = dict(
            self.app,
            status='passed',
            job_cleanup=True,
            scope='launch-window-screenshot-normal-close',
            screenshot=screenshot,
            flow=flow,
            process_id=123,
            session_id=2,
            window_handle=456,
        )
        gui['dialog_picker_checks'] = self.picker_checks()
        gui['language_checks'] = self.language_checks(flow)
        self.result.update(status='passed', tests=[dict(self.test, status='passed', job_cleanup=True, exit_code=0, passed=3, failed=0, ignored=1, stdout=stdout, stderr=stderr)], gui=gui, transport={'kind': 'ssh', 'host_platform': 'Unix', 'guest_cleanup': True, 'raw_cleanup': clean_controller_cleanup()})
        checks = gui['language_checks']
        records = (checks['selections'] +
                   [row['blocked_recovery'] for row in checks['selections'][:3]] +
                   [checks['valid_active_recovery']['child']] +
                   checks['valid_active_recovery']['observations'])
        self.result['process_job_cleanup'] = [
            {'pid': row['pid'], 'process_start_time_utc_ticks': row['process_start_time_utc_ticks'],
             'status': 'clean', 'job_empty': True, 'job_closed': True,
             'capture_complete': True, 'had_survivors': False,
             'forced_termination': False, 'active_processes_at_close': 0}
            for row in records
        ]

    def language_checks(self, baseline_flow):
        locales = (
            ('ko', 0, 2, '언어(&L) · 다음 실행부터', '시스템 언어', '이름 앞에 문자열 붙이기...'),
            ('en', 2, 3, '&Language · next startup', 'System language', 'Add a name prefix...'),
            ('ja', 3, 1, '言語(&L) · 次回起動から', 'システム言語', '名前の先頭に文字列を追加...'),
            ('ko', 1, 0, '언어(&L) · 다음 실행부터', '시스템 언어', '이름 앞에 문자열 붙이기...'),
        )
        selections = []
        for index, (language, before, after, label, system, rail_name) in enumerate(locales):
            preference = {'value': before, 'sha256': format(before + 1, '064x')}
            saved = {'value': after, 'sha256': format(after + 1, '064x')}
            menu = {'parent': label, 'options': [system, '한국어', 'English', '日本語'],
                    'checked_command': 0x9020 + before}
            rail = {'automation_id': '32773', 'name': rail_name,
                    'bounds': {'x': 30, 'y': 50, 'width': 90, 'height': 40}}
            pid, hwnd = 200 + index, 600 + index
            process_start = str(638974000000000000 + index)
            model_cells = (['vm-confirmed-vm-flow-source.txt',
                            'pending-vm-confirmed-vm-flow-source.txt', 'C:\\fixture',
                            'C:\\fixture\\vm-confirmed-vm-flow-source.txt']
                           if index == 1 else
                           ['vm-confirmed-vm-flow-source.txt', 'vm-confirmed-vm-flow-source.txt',
                            'C:\\fixture', 'C:\\fixture\\vm-confirmed-vm-flow-source.txt']
                           if index == 2 else [])
            model = {'rows': int(bool(model_cells)), 'cells': model_cells}
            stages = []
            for phase in (['alt-v', 'language-open'] +
                          ['down-' + str(step) for step in range(1, after + 1)] + ['pre-enter']):
                highlighted = (0 if phase == 'language-open' else
                               int(phase[5:]) if phase.startswith('down-') else
                               after if phase == 'pre-enter' else None)
                states = [0x80 if position == highlighted else 0 for position in range(4)]
                popups = [
                    {'hwnd': 900 + index * 2 + popup, 'owner': hwnd,
                     'process_id': pid, 'class': '#32768', 'visible': True,
                     'bounds': {'left': 10 + popup * 200, 'top': 10,
                                'right': 200 + popup * 200, 'bottom': 200}}
                    for popup in range(1 if phase == 'alt-v' else 2)
                ]
                stages.append({'phase': phase, 'pid': pid, 'session_id': 2, 'hwnd': hwnd,
                               'thread_id': 500 + index, 'language_handle': 800 + index,
                               'menu_owner': hwnd,
                               'gui_flags': 0x4 if phase == 'alt-v' else 0x14,
                               'view_language_state': 0x80 if phase == 'language-open' else 0,
                               'top_states': [0, 0, 0x80, 0, 0, 0],
                               'view_states': [0] * 9 + [0x80 if phase == 'language-open' else 0],
                               'popup_count': len(popups),
                               'popups': popups,
                               'commands': list(range(0x9020, 0x9024)), 'states': states,
                               'highlighted_indices': ([] if highlighted is None else [highlighted])})
            choice = {'input': 'native-menu-keyboard', 'pid': pid, 'hwnd': hwnd, 'session_id': 2,
                      'before': copy.deepcopy(menu),
                      'after': dict(menu, checked_command=0x9020 + after),
                      'model_rows_before': model['rows'], 'model_rows_after': model['rows'],
                      'model_before': copy.deepcopy(model), 'model_after': copy.deepcopy(model),
                      'rail_before': copy.deepcopy(rail), 'rail_after': copy.deepcopy(rail),
                      'preference': saved, 'input_trace': stages, 'status_before': '',
                      'post_enter': [{'status': 'UI language saved.', 'preference': saved,
                                      'preference_read_error': None,
                                      'checked_command': 0x9020 + after,
                                      'menu_read_error': None, 'owned_modals': []}]}
            if index == 1:
                choice['pending_file_before'] = {'content_sha256': 'c' * 64,
                                                 'file_identity_sha256': 'e' * 64}
                choice['pending_file_after'] = copy.deepcopy(choice['pending_file_before'])
            blocked = None
            if index < 3:
                marker = b'DarkReNamer bounded invalid active journal fixture'
                journal_before = {'bytes': len(marker),
                                  'sha256': hashlib.sha256(marker).hexdigest(),
                                  'file_identity_sha256': 'd' * 64}
                journal_live = {'bytes': len(marker), 'file_identity_sha256': 'd' * 64,
                                'content_read_status': 'sharing-denied', 'native_error': 32,
                                'probe_access': 'read', 'probe_share_mode': 'read-write-delete'}
                title, guidance = {
                    'ko': ('DarkReNamer - 복구 상태', '새 적용은 잠겼습니다.'),
                    'en': ('DarkReNamer - Recovery status', 'Apply is locked.'),
                    'ja': ('DarkReNamer - 復旧状態', '適用をロックしました。'),
                }[language]
                blocked_ticks = str(638974000000000010 + index)
                blocked = {'language': language, 'pid': 300 + index, 'hwnd': 700 + index,
                           'process_start_time_utc_ticks': blocked_ticks,
                           'process_lifecycle': {'pid': 300 + index,
                                                 'start_time_utc_ticks': blocked_ticks},
                           'session_id': 2, 'title': title, 'lock_guidance': guidance,
                           'ok_control': {'selection_contract': 'sole-native-messagebox-button',
                                          'native_button_count': 1,
                                          'automation_id': '', 'native_control_id': 2,
                                          'native_parent_bound': True,
                                          'native_class': 'Button', 'enabled': True},
                           'notice_hwnd': 900 + index,
                           'notice_bounds': {'width': 500, 'height': 300},
                           'apply_enabled': False, 'model_rows': 0,
                           'journal_sha256': journal_before['sha256'], 'journal_unchanged': True,
                           'journal_before': journal_before, 'journal_live': journal_live,
                           'journal_after_close': copy.deepcopy(journal_before),
                           'normal_close': True, 'process_job_clean': True,
                           'notice_capture': self.language_capture(language + '-blocked-recovery.png'),
                           'notice_capture_foreground': self.foreground_observation(
                               language + ' blocked recovery notice', 300 + index,
                               900 + index, 2, '#32770')}
            selections.append({'language': language, 'pid': pid, 'hwnd': hwnd, 'session_id': 2,
                               'process_start_time_utc_ticks': process_start,
                               'process_lifecycle': {'pid': pid, 'start_time_utc_ticks': process_start},
                               'startup_preference': preference, 'startup_menu': menu,
                               'startup_rail': rail, 'choice': choice,
                               'startup_capture': (self.language_capture(language + '-language-main.png')
                                                   if index < 3 else None),
                               'startup_capture_foreground': (
                                   self.foreground_observation(language + ' language main workbench',
                                                               pid, hwnd, 2, 'DarkReNamerWindow')
                                   if index < 3 else None),
                               'blocked_recovery': blocked})
        selections.append({'language': 'ko', 'pid': 204, 'hwnd': 604, 'session_id': 2,
                           'process_start_time_utc_ticks': '638974000000000004',
                           'process_lifecycle': {'pid': 204, 'start_time_utc_ticks': '638974000000000004'},
                           'startup_preference': copy.deepcopy(selections[-1]['choice']['preference']),
                           'startup_menu': {'parent': '언어(&L) · 다음 실행부터',
                                            'options': ['시스템 언어', '한국어', 'English', '日本語'],
                                            'checked_command': 0x9020},
                           'startup_rail': copy.deepcopy(selections[0]['startup_rail']),
                           'choice': None, 'blocked_recovery': None,
                           'startup_capture': None, 'startup_capture_foreground': None})
        flows = []
        for language in ('en', 'ja'):
            flow = copy.deepcopy(baseline_flow)
            title, question, no_overwrite = {
                'en': ('DarkReNamer - Confirm safe Apply', 'Apply the planned file changes?',
                       'Existing files will not be overwritten.'),
                'ja': ('DarkReNamer - 安全な適用の確認', '計画されたファイル変更を適用しますか？',
                       '既存のファイルは上書きしません。'),
            }[language]
            flow['localized_confirmation'].update(title=title, question=question,
                                                  no_overwrite=no_overwrite)
            blocked_title, occupied_reason = {
                'en': ('DarkReNamer - Apply blocked', 'The destination name is already in use.'),
                'ja': ('DarkReNamer - 適用をブロック', '変更先の名前はすでに使用されています。'),
            }[language]
            flow['occupied_destination'].update(title=blocked_title, reason=occupied_reason)
            selection = selections[1 if language == 'en' else 2]
            flow.update(process_id=selection['pid'], session_id=selection['session_id'],
                        window_handle=selection['hwnd'],
                        process_start_time_utc_ticks=selection['process_start_time_utc_ticks'],
                        prefix_prompt_capture=self.language_capture(language + '-prefix-prompt.png'),
                        prefix_prompt_hwnd=800 + selection['pid'])
            flow['foreground_observations'] = [
                self.foreground_observation('prefix prompt', selection['pid'],
                                            800 + selection['pid'], 2, 'DarkReNamerInputWindow'),
                self.foreground_observation('production rename preview', selection['pid'],
                                            selection['hwnd'], 2, 'DarkReNamerWindow'),
                self.foreground_observation('apply confirmation dialog', selection['pid'],
                                            900 + selection['pid'], 2, '#32770'),
            ]
            flow['screenshots'] = [
                dict(self.artifact(language + '-rename-preview.png', b'\x89PNG\r\n\x1a\npreview'),
                     width=900, height=700),
                dict(self.artifact(language + '-apply-confirmation.png', b'\x89PNG\r\n\x1a\nconfirmation'),
                     width=500, height=300),
            ]
            source = {'name': 'vm-flow-source.txt', 'kind': 'file', 'bytes': 70,
                      'content_sha256': 'c' * 64, 'file_identity_sha256': 'e' * 64}
            destination = dict(source, name='vm-confirmed-vm-flow-source.txt')
            flow['checkpoints'] = [
                {'phase': phase, 'fixture_entries': [copy.deepcopy(source if phase in
                    ('initial', 'after_cancel') else destination)],
                 'journal_entries': [{'name': 'runtime.lock', 'kind': 'file', 'bytes': 0}]}
                for phase in ('initial', 'after_cancel', 'after_apply', 'post_close')
            ]
            flow['prelaunch_checkpoints'] = [copy.deepcopy(flow['checkpoints'][0])]
            flows.append({'language': language, 'flow': flow})
        return {'schema_version': 1, 'status': 'passed',
                'scope': 'source-built-three-language-native-menu',
                'application_sha256': self.app['sha256'],
                'selections': selections, 'flows': flows,
                'valid_active_recovery': self.valid_active_recovery(selections),
                'system_resolution': {'language': 'ko', 'selected_tag': 'ko-KR',
                                      'preferred_tags': ['fr-FR', 'ko-KR', 'en-US']},
                'restored_preference': selections[-2]['choice']['preference']}

    def valid_active_recovery(self, selections):
        files = [
            {'name': name, 'bytes': len(content),
             'content_sha256': hashlib.sha256(content).hexdigest(),
             'file_identity_sha256': str(index + 1) * 64}
            for index, (name, content) in enumerate((
                ('.__darknamer_0000000000000001_00000000000000000000000000000001_00000000_00.tmp',
                 b'entry-a'), ('b.txt', b'entry-b'),
                ('sentinel.txt', b'sentinel-work')))
        ]
        partial = {'files': files, 'journal': {'bytes': 128, 'sha256': 'a' * 64,
                                               'file_identity_sha256': 'b' * 64}}
        live = {'files': copy.deepcopy(files),
                'journal': {'bytes': 128, 'file_identity_sha256': 'b' * 64,
                            'content_read_status': 'sharing-denied', 'native_error': 32,
                            'probe_access': 'read', 'probe_share_mode': 'read-write-delete'}}
        rows = []
        for index, (language, preference, next_preference, title, question, guidance) in enumerate((
                ('ko', 0, 2, 'DarkReNamer - 이전 변경 복구 확인',
                 '이전 실행에서 중단된 이름 변경을 복구하시겠습니까?',
                 '복구를 선택하면 보존된 저널과 현재 파일 신원을 다시 검증한 뒤 필요한 역방향 이름 변경을 수행합니다. 취소하면 어떤 파일도 변경하지 않고 복구 잠금을 유지합니다.'),
                ('en', 2, 3, 'DarkReNamer - Confirm recovery',
                 'Recover name changes interrupted in the previous run?',
                 'Recover checks the retained journal and current file identities again before reversing changes as needed. Cancel changes no files and keeps recovery locked.'),
                ('ja', 3, None, 'DarkReNamer - 復旧の確認',
                 '前回の実行で中断された名前変更を復旧しますか？',
                 '復旧を選ぶと、保持されたジャーナルと現在のファイル識別情報を再検証して必要な逆方向の名前変更を行います。キャンセルするとファイルは変更されず、復旧ロックが維持されます。'))):
            pid, main_hwnd, notice_hwnd = 400 + index, 1000 + index, 1100 + index
            choice = None
            if next_preference is not None:
                source = selections[index]['choice']
                choice = copy.deepcopy(source)
                choice.update(pid=pid, hwnd=main_hwnd, session_id=2,
                              model_rows_before=0, model_rows_after=0,
                              model_before={'rows': 0, 'cells': []},
                              model_after={'rows': 0, 'cells': []})
                for stage in choice['input_trace']:
                    stage.update(pid=pid, hwnd=main_hwnd, menu_owner=main_hwnd,
                                 thread_id=700 + index, language_handle=1200 + index)
                    for popup in stage['popups']:
                        popup.update(process_id=pid, owner=main_hwnd)
                choice.pop('pending_file_before', None)
                choice.pop('pending_file_after', None)
            rows.append({
                'language': language,
                'startup_preference': {'value': preference,
                                       'sha256': format(preference + 1, '064x')},
                'pid': pid, 'session_id': 2,
                'process_start_time_utc_ticks': str(638975000000000000 + index),
                'process_lifecycle': {'pid': pid,
                                      'start_time_utc_ticks': str(638975000000000000 + index)},
                'main_hwnd': main_hwnd, 'notice_hwnd': notice_hwnd,
                'title': title, 'question': question, 'cancel_guidance': guidance,
                'cancel_default_focused': True, 'apply_locked_after_cancel': True,
                'apply_locked_after_choice': True,
                'notice_bounds': {'x': 100, 'y': 100, 'width': 540, 'height': 320},
                'cancel_bounds': {'x': 520, 'y': 350, 'width': 80, 'height': 30},
                'before': copy.deepcopy(partial), 'at_startup': copy.deepcopy(live),
                'after_cancel': copy.deepcopy(live), 'after_choice': copy.deepcopy(live),
                'after_close': copy.deepcopy(partial),
                'choice': choice, 'normal_close': True, 'process_job_clean': True,
                'notice_capture': self.language_capture(language + '-valid-active-recovery.png'),
                'notice_capture_foreground': self.foreground_observation(
                    language + ' valid-active recovery confirmation', pid, notice_hwnd, 2, '#32770'),
            })
        return {'schema_version': 1, 'status': 'passed',
                'scope': 'authentic-crash-child-three-language-default-cancel',
                'child': {'test_name': 'windows::tests::crash_recovery_child',
                          'test_file': self.test['file'], 'test_sha256': self.test['sha256'],
                          'arguments': '--exact windows::tests::crash_recovery_child --nocapture --test-threads=1',
                          'graph': 'swap', 'crash_point': 'forward-completed-0',
                          'exit_code': 86, 'pid': 399,
                          'process_start_time_utc_ticks': '638975000000000099',
                          'process_lifecycle': {'pid': 399,
                                                'start_time_utc_ticks': '638975000000000099'},
                          'exit_semantics': 'expected-abrupt-crash-point',
                          'single_process_job': True, 'job_clean': True,
                          'job_had_survivors': False, 'job_forced_termination': False},
                'partial': partial, 'observations': rows, 'final': copy.deepcopy(partial),
                'fixture_cleanup': 'verified-owned-root'}

    @staticmethod
    def picker_checks():
        actions = []
        for command, title, acceptance in (
                (0x801D, '파일에서 경로 목록 추가', 'file'),
                (0x801C, '바꿀 파일 이름 불러오기', 'file'),
                (0x8013, '모든 파일을 이동할 대상 폴더 선택', 'folder')):
            for action in ('cancel', acceptance):
                model = dict(rows=0, cells=[]) if command == 0x801D else dict(rows=1, cells=['선택-😀.txt', '선택-😀.txt', 'C:\\fixture'])
                selected = dict(rows=1, cells=['선택-😀.txt', '선택-😀.txt' if command == 0x801D else '변경-😀.txt', 'C:\\fixture'])
                actions.append(dict(command=command, title=title, action=action,
                                    process_id=123, session_id=2, owner_handle=456, dialog_handle=789,
                                    native_owner_disabled=True, owner_enabled_after=True,
                                    foreground_restored=True, focus_process_bound=True,
                                    filters=[] if acceptance == 'folder' else ['텍스트 파일 (*.txt)', '모든 파일 (*.*)'],
                                    **({'model_unchanged': True, 'model_before': model, 'model_after': model}
                                       if action == 'cancel' else {'expected_model_observed': True, 'default_extension_exercised': command == 0x801C, 'expected_model': selected, 'observed_model': selected})))
        return dict(schema_version=1, status='passed', actions=actions,
                    filesystem_unchanged=True, model_restored_empty=True)

    def test_picker_checks_reject_missing_actions_and_incomplete_observations(self):
        gui = self.result['gui']
        for key in ('native_owner_disabled', 'owner_enabled_after', 'foreground_restored',
                    'focus_process_bound', 'model_unchanged'):
            with self.subTest(key=key):
                checks = self.picker_checks()
                checks['actions'][0][key] = False
                with self.assertRaises(ValueError):
                    vm.verify_picker_checks(checks, gui)
        checks = self.picker_checks()
        checks['actions'].pop()
        with self.assertRaises(ValueError):
            vm.verify_picker_checks(checks, gui)
        gui.pop('dialog_picker_checks')
        with self.assertRaisesRegex(ValueError, 'picker checks'):
            self.verify()

    def test_picker_checks_reject_wrong_binding_filter_and_acceptance(self):
        gui = self.result['gui']
        for key, value in (('process_id', 124), ('session_id', 3), ('owner_handle', 789),
                           ('dialog_handle', 456), ('filters', []), ('expected_model_observed', False),
                           ('observed_model', {'rows': 0, 'cells': []}), ('expected_model', None)):
            with self.subTest(key=key):
                checks = self.picker_checks()
                checks['actions'][1][key] = value
                with self.assertRaises(ValueError):
                    vm.verify_picker_checks(checks, gui)

    def test_language_menu_trace_requires_settled_system_before_first_down(self):
        choice = copy.deepcopy(self.result['gui']['language_checks']['selections'][0]['choice'])
        trace = choice['input_trace']
        trace[1]['states'] = [0] * 4
        trace[1]['highlighted_indices'] = []
        with self.assertRaisesRegex(ValueError, 'settle on enabled System'):
            vm.verify_language_menu_input_trace(choice, 0x9022)
        trace[1]['states'] = [0x80, 0, 0, 0]
        trace[1]['highlighted_indices'] = [0]
        vm.verify_language_menu_input_trace(choice, 0x9022)
        trace.insert(2, copy.deepcopy(trace[2]))
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            vm.verify_language_menu_input_trace(choice, 0x9022)

    def test_language_acceptance_requires_bound_menu_persistence_and_file_outcomes(self):
        checks = self.result['gui']['language_checks']
        self.assertTrue(vm.verify_language_checks(self.root, self.manifest, checks,
                                                  self.result['gui']['flow'],
                                                  self.result['process_job_cleanup']))
        mutations = (
            lambda row: row['selections'][1]['startup_menu'].update(parent='언어(&L) · 다음 실행부터'),
            lambda row: row['selections'][2]['choice'].update(model_rows_after=2),
            lambda row: row['selections'][0]['choice']['input_trace'][-1].update(menu_owner=999),
            lambda row: row['selections'][0]['choice']['input_trace'][-1]['states'].__setitem__(2, 0),
            lambda row: row['selections'][0]['choice']['input_trace'][-1].update(gui_flags=0),
            lambda row: row['selections'][0]['choice']['input_trace'][0].update(popups=[]),
            lambda row: row['selections'][0]['choice']['input_trace'][0].update(popup_count=2),
            lambda row: row['selections'][0]['choice']['input_trace'][1].update(
                view_language_state=0, view_states=[0] * 10),
            lambda row: row['selections'][0]['choice']['input_trace'][1].update(
                states=[0x80, 0x80, 0, 0], highlighted_indices=[0, 1]),
            lambda row: row['selections'][0]['choice']['input_trace'][1].update(
                states=[0] * 4, highlighted_indices=[]),
            lambda row: row['selections'][0]['choice']['input_trace'][0]['popups'][0].update(
                process_id=999),
            lambda row: row['selections'][0]['choice']['input_trace'][0]['popups'][0].update(
                **{'class': '#32770'}),
            lambda row: row['selections'][0]['choice']['input_trace'][1]['top_states'].__setitem__(2, 0),
            lambda row: row['selections'][0]['choice']['input_trace'][1]['view_states'].__setitem__(9, 0),
            lambda row: row['selections'][0]['choice']['input_trace'][-1]['popups'][1].update(
                hwnd=row['selections'][0]['choice']['input_trace'][-1]['popups'][0]['hwnd']),
            lambda row: row['selections'][0]['choice']['input_trace'][-1]['popups'][1].update(hwnd=999),
            lambda row: row['selections'][0]['choice']['input_trace'][0]['popups'][0]['bounds'].update(
                right=5000),
            lambda row: row['selections'][0]['choice']['post_enter'][-1].update(preference=None),
            lambda row: row['selections'][1]['choice']['preference'].update(value=1),
            lambda row: row['flows'][0]['flow'].update(confirmed_destination_present=False),
            lambda row: row['flows'][1]['flow']['checkpoints'][2]['fixture_entries'][0].update(
                content_sha256='0' * 64),
            lambda row: row.update(restored_preference={'value': 1, 'sha256': '0' * 64}),
            lambda row: row['system_resolution'].update(selected_tag='en-US'),
            lambda row: row['selections'][-1]['startup_rail'].update(name='Add a name prefix...'),
            lambda row: row['selections'][1]['blocked_recovery'].update(journal_unchanged=False),
            lambda row: row['selections'][1]['blocked_recovery']['journal_live'].update(native_error=5),
            lambda row: row['selections'][1]['blocked_recovery']['journal_live'].update(
                probe_share_mode='read-write'),
            lambda row: row['selections'][1]['blocked_recovery']['journal_live'].update(bytes=1),
            lambda row: row['selections'][1]['blocked_recovery']['journal_live'].update(
                file_identity_sha256='0' * 64),
            lambda row: row['selections'][1]['blocked_recovery']['journal_live'].update(sha256='0' * 64),
            lambda row: row['selections'][1]['blocked_recovery']['journal_after_close'].update(
                sha256='0' * 64),
            lambda row: row['selections'][1]['blocked_recovery']['ok_control'].update(native_control_id=0),
            lambda row: row['selections'][1]['blocked_recovery']['ok_control'].update(native_control_id=-1),
            lambda row: row['selections'][1]['blocked_recovery']['ok_control'].update(native_control_id=True),
            lambda row: row['selections'][1]['blocked_recovery']['ok_control'].update(native_button_count=2),
            lambda row: row['selections'][1]['blocked_recovery']['ok_control'].update(native_button_count=True),
            lambda row: row['flows'][0]['flow']['occupied_destination'].update(destination_unchanged=False),
            lambda row: row['flows'][0]['flow']['occupied_destination']['ok_control'].update(native_parent_bound=False),
            lambda row: row['flows'][0]['flow']['occupied_destination']['ok_control'].update(
                selection_contract='idok-guess'),
            lambda row: row['flows'][0]['flow']['occupied_destination']['ok_control'].update(enabled=False),
            lambda row: row['flows'][0]['flow']['occupied_destination'].update(
                destination_after_file_identity_sha256='0' * 64),
            lambda row: row['flows'][0]['flow'].update(process_id=999),
            lambda row: row['flows'][1]['flow'].update(process_start_time_utc_ticks='638974000000000099'),
            lambda row: row['selections'][1]['choice']['model_after']['cells'].__setitem__(1, 'lost-pending.txt'),
            lambda row: row['selections'][1]['choice']['pending_file_after'].update(content_sha256='0' * 64),
            lambda row: row['selections'][2]['startup_capture'].update(width=99),
            lambda row: row['selections'][0]['startup_capture_foreground']['final'].update(process_id=999),
            lambda row: row['selections'][2]['blocked_recovery']['notice_capture'].update(bytes=1),
            lambda row: row['selections'][2]['blocked_recovery'].update(notice_hwnd=999),
            lambda row: row['flows'][1]['flow']['prefix_prompt_capture'].update(sha256='0' * 64),
            lambda row: row['flows'][1]['flow'].update(prefix_prompt_hwnd=999),
            lambda row: row['valid_active_recovery']['child'].update(exit_code=0),
            lambda row: row['valid_active_recovery']['child'].update(test_sha256='0' * 64),
            lambda row: row['valid_active_recovery']['partial']['files'][0].update(
                content_sha256='0' * 64),
            lambda row: row['valid_active_recovery']['observations'][1]['after_cancel']['journal'].update(
                sha256='0' * 64),
            lambda row: row['valid_active_recovery']['observations'][1]['after_cancel']['journal'].update(
                native_error=5),
            lambda row: row['valid_active_recovery']['observations'][1]['after_cancel']['journal'].update(
                bytes=129),
            lambda row: row['valid_active_recovery']['observations'][1]['after_cancel']['journal'].update(
                file_identity_sha256='0' * 64),
            lambda row: row['valid_active_recovery']['observations'][2].update(
                cancel_default_focused=False),
            lambda row: row['valid_active_recovery']['observations'][0]['notice_capture'].update(
                width=999),
            lambda row: row['valid_active_recovery']['observations'][1]['notice_capture_foreground']['final'].update(
                process_id=999),
            lambda row: row['valid_active_recovery']['observations'][2].update(
                apply_locked_after_cancel=False),
            lambda row: row['valid_active_recovery']['observations'][0].update(
                apply_locked_after_choice=False),
            lambda row: row['valid_active_recovery']['observations'][1]['cancel_bounds'].update(
                x=700),
            lambda row: row['valid_active_recovery']['observations'][1]['startup_preference'].update(
                value=1),
        )
        for mutate in mutations:
            with self.subTest(mutation=mutate.__code__.co_firstlineno):
                damaged = copy.deepcopy(checks)
                mutate(damaged)
                with self.assertRaises(ValueError):
                    vm.verify_language_checks(self.root, self.manifest, damaged,
                                              self.result['gui']['flow'],
                                              self.result['process_job_cleanup'])
        self.result['gui'].pop('language_checks')
        with self.assertRaisesRegex(ValueError, 'language acceptance'):
            self.verify()

    def test_language_flow_reused_startup_requires_exact_runtime_lock(self):
        checks = self.result['gui']['language_checks']
        self.assertTrue(vm.verify_language_checks(self.root, self.manifest, checks,
                                                  self.result['gui']['flow'],
                                                  self.result['process_job_cleanup']))
        mutations = (
            lambda flow: flow.pop('prelaunch_checkpoints'),
            lambda flow: flow['prelaunch_checkpoints'][0].update(journal_entries=[]),
            lambda flow: flow['prelaunch_checkpoints'][0]['journal_entries'][0].update(
                name='active.drj'),
            lambda flow: flow['prelaunch_checkpoints'][0]['journal_entries'][0].update(bytes=1),
            lambda flow: flow['prelaunch_checkpoints'][0]['journal_entries'][0].update(bytes=False),
            lambda flow: flow['prelaunch_checkpoints'][0]['journal_entries'].append(
                {'name': 'runtime.lock', 'kind': 'file', 'bytes': 0}),
            lambda flow: flow['prelaunch_checkpoints'][0]['fixture_entries'][0].update(
                file_identity_sha256='0' * 64),
            lambda flow: flow['checkpoints'][0].update(journal_entries=[]),
        )
        for language in ('en', 'ja'):
            for mutate in mutations:
                with self.subTest(language=language, mutation=mutate.__code__.co_firstlineno):
                    damaged = copy.deepcopy(checks)
                    flow = damaged['flows'][0 if language == 'en' else 1]['flow']
                    mutate(flow)
                    with self.assertRaises(ValueError):
                        vm.verify_language_checks(self.root, self.manifest, damaged,
                                                  self.result['gui']['flow'],
                                                  self.result['process_job_cleanup'])

    def test_language_process_lifecycles_match_clean_job_ledger(self):
        checks = self.result['gui']['language_checks']
        jobs = self.result['process_job_cleanup']
        vm.verify_language_process_jobs(checks, jobs)
        record_mutations = (
            lambda row: row['selections'][1].pop('process_lifecycle'),
            lambda row: row['selections'][1]['process_lifecycle'].update(pid=999),
            lambda row: row['selections'][1]['blocked_recovery']['process_lifecycle'].update(
                start_time_utc_ticks='638974000000000099'),
            lambda row: row['valid_active_recovery']['child']['process_lifecycle'].update(pid=999),
            lambda row: row['valid_active_recovery']['observations'][0].update(
                process_start_time_utc_ticks='638975000000000099'),
            lambda row: row['selections'][2]['process_lifecycle'].update(
                **row['selections'][1]['process_lifecycle']),
        )
        for mutate in record_mutations:
            with self.subTest(record=mutate.__code__.co_firstlineno):
                damaged = copy.deepcopy(checks)
                mutate(damaged)
                with self.assertRaises(ValueError):
                    vm.verify_language_process_jobs(damaged, jobs)
        job_mutations = (
            lambda rows: rows.pop(),
            lambda rows: rows[0].update(process_start_time_utc_ticks='638974000000000099'),
            lambda rows: rows.append(copy.deepcopy(rows[0])),
            lambda rows: rows[0].update(forced_termination=True),
            lambda rows: rows[0].update(job_closed=False),
        )
        for mutate in job_mutations:
            with self.subTest(job=mutate.__code__.co_firstlineno):
                damaged = copy.deepcopy(jobs)
                mutate(damaged)
                with self.assertRaises(ValueError):
                    vm.verify_language_process_jobs(checks, damaged)

    def test_language_capture_rejects_invalid_png_structure_and_digest(self):
        checks = self.result['gui']['language_checks']
        record = checks['selections'][0]['startup_capture']
        path = self.root / record['file']
        original = path.read_bytes()
        for damaged in (original[:8] + b'bad-header' + original[18:], original[:-12] + b'bad-trailer!!'):
            with self.subTest(damaged=damaged[8:20]):
                path.write_bytes(damaged)
                record['sha256'] = hashlib.sha256(damaged).hexdigest()
                record['bytes'] = len(damaged)
                with self.assertRaisesRegex(ValueError, 'PNG structure'):
                    vm.verify_language_checks(self.root, self.manifest, checks,
                                              self.result['gui']['flow'],
                                              self.result['process_job_cleanup'])
        path.write_bytes(original)
        record['sha256'] = hashlib.sha256(original).hexdigest()
        record['bytes'] = len(original)

    def artifact(self, name, data):
        (self.root / name).write_bytes(data)
        return {'file': name, 'sha256': hashlib.sha256(data).hexdigest()}

    def output_artifact(self, name, data):
        return dict(self.artifact(name, data), bytes=len(data))

    def verify(self):
        return vm.verify_result(self.root, self.manifest, self.result)

    def refresh_profile_output(self, order='hidden-visible', *, v2=False, v3=False, v4=False):
        if sum((v2, v3, v4)) > 1:
            raise ValueError('A diagnostic fixture cannot mix two schemas.')
        long_paths = ('long-hidden', 'long-hidden-unchanged',
                      'long-visible', 'long-visible-unchanged')
        if order == 'visible-hidden':
            long_paths = long_paths[2:] + long_paths[:2]
        rows = []
        scenarios = vm.REFRESH_PROFILE_PREFIX_SCENARIOS + (
            (vm.REFRESH_PROFILE_DISTINCT_SCENARIO,) if v4 else ()) + long_paths
        for scenario in scenarios:
            row = {'kind': (vm.REFRESH_PROFILE_V4_KIND if v4 else
                            vm.REFRESH_PROFILE_V3_KIND if v3 else
                            vm.REFRESH_PROFILE_V2_KIND if v2 else vm.REFRESH_PROFILE_V1_KIND),
                   'scenario': scenario,
                   **{name: 0 for name in (vm.REFRESH_PROFILE_V3_COUNTERS if v3 or v4 else
                                            vm.REFRESH_PROFILE_V2_COUNTERS if v2 else
                                            vm.REFRESH_PROFILE_COUNTERS)}}
            if v2 or v3 or v4:
                row.update(schema_version=4 if v4 else 3 if v3 else 2,
                           icon_worker_attached=False)
            count = 100 if scenario == 'ordinary-100' else (
                1000 if scenario == 'ordinary-1000' or scenario.startswith('long-') else 10000)
            formatted = 26500 if scenario == 'ordinary-10000' else (
                0 if 'proposal-' in scenario else count)
            row.update(rows=count, rows_formatted=formatted, timestamp_values=2 * formatted,
                       row_values_inclusive_ns=20 if formatted else 0,
                       row_values_exclusive_ns=10 if formatted else 0,
                       timestamps_nested_ns=(10 if v2 or v3 or v4 else 5) if formatted else 0)
            if v3 or v4:
                row['native_row_insertions'] = (
                    100 if scenario == 'ordinary-100' else
                    900 if scenario == 'ordinary-1000' else
                    9000 if scenario == 'ordinary-10000' else
                    1000 if scenario.startswith('long-') and 'unchanged' not in scenario else 0)
            if v2 or v3 or v4:
                row.update(render_icon_cache_hits=max(0, formatted - 1),
                           render_icon_cache_misses=int(formatted > 0))
                if v3 or v4:
                    row.update(normal_staged_rows_peak=int(formatted > 0),
                               normal_logical_staged_payload_bytes_peak=128 if formatted else 0,
                               fallback_staged_rows_peak=0,
                               fallback_logical_staged_payload_bytes_peak=0,
                               rendered_vec_growth_events=int(row['native_row_insertions'] > 0),
                               rendered_vec_capacity_bytes_peak=count * 128 if formatted else 0,
                               repeated_nonzero_filetime_inputs=(
                                   0 if scenario == vm.REFRESH_PROFILE_DISTINCT_SCENARIO else
                                   52996 if scenario == 'ordinary-10000' else
                                   max(0, 2 * formatted - 1)))
            else:
                row.update(cache_hits=max(0, formatted - 1), cache_misses=int(formatted > 0),
                           shell_calls=int(formatted > 0),
                           shell_nested_ns=5 if formatted else 0,
                           shell_max_ns=5 if formatted else 0)
            rows.append(json.dumps(row))
        return ('running 1 test\ntest ' + vm.REFRESH_PROFILE_TEST +
                ' ... ' + rows[0] + '\n' + '\n'.join(rows[1:]) +
                '\nok\ntest result: ok. 1 passed; 0 failed; 0 ignored; '
                '0 measured; 3 filtered out; finished in 0.01s\n')

    def test_fixed_refresh_profile_records_require_scenarios_and_consistent_counters(self):
        for order in vm.REFRESH_PROFILE_ORDERS:
            self.assertEqual(len(vm.verify_refresh_profile_records(
                self.refresh_profile_output(order), order)), 11)
        with self.assertRaisesRegex(ValueError, 'inventory or order'):
            vm.verify_refresh_profile_records(self.refresh_profile_output(), 'visible-hidden')
        with self.assertRaisesRegex(ValueError, 'counters'):
            vm.verify_refresh_profile_records(
                self.refresh_profile_output().replace('"timestamp_values": 200',
                                                      '"timestamp_values": 199', 1),
                'hidden-visible')

    def test_refresh_profile_rejects_overlapping_time_totals_and_wrong_workload(self):
        with self.assertRaisesRegex(ValueError, 'counters'):
            vm.verify_refresh_profile_records(
                self.refresh_profile_output().replace('"row_values_exclusive_ns": 10',
                                                      '"row_values_exclusive_ns": 11', 1),
                'hidden-visible')
        with self.assertRaisesRegex(ValueError, 'cardinality'):
            vm.verify_refresh_profile_records(
                self.refresh_profile_output().replace('"rows": 100', '"rows": 99', 1),
                'hidden-visible')

    def test_async_refresh_profile_has_separate_detached_attribution(self):
        for order in vm.REFRESH_PROFILE_ORDERS:
            self.assertEqual(len(vm.verify_refresh_profile_records(
                self.refresh_profile_output(order, v2=True), order)), 11)
        valid = self.refresh_profile_output(v2=True)
        for old_key in ('shell_nested_ns', 'shell_max_ns', 'shell_calls',
                        'cache_hits', 'cache_misses'):
            with self.assertRaisesRegex(ValueError, 'counters'):
                vm.verify_refresh_profile_records(
                    valid.replace('"schema_version": 2',
                                  '"schema_version": 2, "' + old_key + '": 0', 1),
                    'hidden-visible')
        for source, replacement in (
                ('"icon_worker_attached": false', '"icon_worker_attached": true'),
                ('"ui_shell_calls": 0', '"ui_shell_calls": 1'),
                ('"icon_request_submissions": 0', '"icon_request_submissions": 1'),
                ('"render_icon_cache_misses": 1', '"render_icon_cache_misses": 2')):
            with self.assertRaisesRegex(ValueError, 'counters'):
                vm.verify_refresh_profile_records(valid.replace(source, replacement, 1),
                                                  'hidden-visible')
        historical = self.refresh_profile_output()
        mixed = valid.replace(
            valid.splitlines()[1], historical.splitlines()[1], 1)
        with self.assertRaisesRegex(ValueError, 'mixed historical'):
            vm.verify_refresh_profile_records(mixed, 'hidden-visible')

    def test_streaming_refresh_profile_requires_exact_schema_and_detached_counts(self):
        for order in vm.REFRESH_PROFILE_ORDERS:
            self.assertEqual(len(vm.verify_refresh_profile_records(
                self.refresh_profile_output(order, v3=True), order)), 11)

        valid = self.refresh_profile_output(v3=True)
        prefix = 'test ' + vm.REFRESH_PROFILE_TEST + ' ... '

        def changed(**fields):
            lines = valid.splitlines()
            self.assertTrue(lines[1].startswith(prefix))
            row = json.loads(lines[1][len(prefix):])
            for key, value in fields.items():
                if value is None:
                    row.pop(key)
                else:
                    row[key] = value
            lines[1] = prefix + json.dumps(row)
            return '\n'.join(lines)

        for key in vm.REFRESH_PROFILE_V3_COUNTERS:
            with self.subTest(missing=key), self.assertRaisesRegex(ValueError, 'counters'):
                vm.verify_refresh_profile_records(changed(**{key: None}), 'hidden-visible')
        for malformed in (
                changed(schema_version=2), changed(icon_worker_attached=True),
                changed(ui_shell_calls=1), changed(icon_request_submissions=1),
                changed(icon_results_drained=1), changed(shell_calls=0),
                changed(normal_staged_rows_peak=-1), changed(normal_staged_rows_peak=True)):
            with self.assertRaisesRegex(ValueError, 'counters'):
                vm.verify_refresh_profile_records(malformed, 'hidden-visible')
        for malformed in (
                changed(normal_staged_rows_peak=0),
                changed(normal_staged_rows_peak=2),
                changed(normal_logical_staged_payload_bytes_peak=0),
                changed(fallback_staged_rows_peak=1),
                changed(fallback_logical_staged_payload_bytes_peak=1),
                changed(rendered_vec_growth_events=101),
                changed(rendered_vec_capacity_bytes_peak=99),
                changed(repeated_nonzero_filetime_inputs=198),
                changed(repeated_nonzero_filetime_inputs=0),
                changed(repeated_nonzero_filetime_inputs=201)):
            with self.assertRaisesRegex(ValueError, 'Streaming refresh diagnostic'):
                vm.verify_refresh_profile_records(malformed, 'hidden-visible')

        proposal_lines = valid.splitlines()
        proposal_index = next(index for index, line in enumerate(proposal_lines)
                              if '-proposal-' in line)
        proposal = json.loads(proposal_lines[proposal_index])
        proposal['rendered_vec_capacity_bytes_peak'] = 128
        proposal_lines[proposal_index] = json.dumps(proposal)
        with self.assertRaisesRegex(ValueError, 'Streaming refresh diagnostic'):
            vm.verify_refresh_profile_records('\n'.join(proposal_lines), 'hidden-visible')

        batched_lines = valid.splitlines()
        batched_index = next(index for index, line in enumerate(batched_lines)
                             if '"scenario": "ordinary-10000"' in line)
        batched = json.loads(batched_lines[batched_index])
        batched['repeated_nonzero_filetime_inputs'] = 52999
        batched_lines[batched_index] = json.dumps(batched)
        with self.assertRaisesRegex(ValueError, 'Streaming refresh diagnostic'):
            vm.verify_refresh_profile_records('\n'.join(batched_lines), 'hidden-visible')

        duplicate = valid.replace('"rows": 100', '"rows": 100, "rows": 100', 1)
        with self.assertRaisesRegex(ValueError, 'duplicate field'):
            vm.verify_refresh_profile_records(duplicate, 'hidden-visible')
        for historical in (self.refresh_profile_output(),
                           self.refresh_profile_output(v2=True)):
            mixed = valid.replace(valid.splitlines()[1], historical.splitlines()[1], 1)
            with self.assertRaisesRegex(ValueError, 'mixed historical'):
                vm.verify_refresh_profile_records(mixed, 'hidden-visible')
        for historical, extra in ((self.refresh_profile_output(), '"schema_version": 1'),
                                  (self.refresh_profile_output(v2=True),
                                   '"normal_staged_rows_peak": 1')):
            injected = historical.replace('"rows": 100', extra + ', "rows": 100', 1)
            with self.assertRaisesRegex(ValueError, 'counters'):
                vm.verify_refresh_profile_records(injected, 'hidden-visible')

    def test_distinct_date_refresh_requires_current_version_and_exact_control(self):
        for order in vm.REFRESH_PROFILE_ORDERS:
            valid = self.refresh_profile_output(order, v4=True)
            self.assertEqual(len(vm.verify_refresh_profile_records(
                valid, order, expected_version=4)), 12)
            with self.assertRaisesRegex(ValueError, 'version'):
                vm.verify_refresh_profile_records(
                    self.refresh_profile_output(order, v3=True), order,
                    expected_version=4)
            lines = valid.splitlines()
            index = next(i for i, line in enumerate(lines)
                         if vm.REFRESH_PROFILE_DISTINCT_SCENARIO in line)
            with self.assertRaisesRegex(ValueError, 'inventory'):
                vm.verify_refresh_profile_records(
                    '\n'.join(lines[:index] + lines[index + 1:]), order,
                    expected_version=4)
            for field, value in (('rows_formatted', 9999), ('timestamp_values', 19999),
                                 ('repeated_nonzero_filetime_inputs', 1),
                                 ('native_cell_updates', 1)):
                changed = lines.copy()
                record = json.loads(changed[index])
                record[field] = value
                changed[index] = json.dumps(record)
                with self.subTest(order=order, field=field), self.assertRaises(ValueError):
                    vm.verify_refresh_profile_records(
                        '\n'.join(changed), order, expected_version=4)

    def test_refresh_profile_cli_is_fixed_to_two_pass_core_bounds(self):
        args = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                   '--profile-refresh-stages'])
        self.assertEqual(args.test_timeout_seconds, 600)
        self.assertEqual(args.task_kind, 'core')
        for invalid in (
            ['--ssh-host', 'prepared-vm', '--profile-refresh-stages',
             '--acceptance-profile-id', vm.V1_PROFILE_ID],
            ['--ssh-host', 'prepared-vm', '--profile-refresh-stages',
             '--test-timeout-seconds', '601'],
            ['--ssh-host', 'prepared-vm', '--profile-refresh-stages',
             '--task-kind', 'ui'],
            ['--prepare-only', '--output', str(self.root / 'prepared'),
             '--profile-refresh-stages'],
        ):
            with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                vm.parse_arguments(invalid)

    def test_six_native_baseline_invocations_require_fixed_diagnostic_and_vm_identity(self):
        identity = '11111111-2222-3333-4444-555555555555'
        base = ['--ssh-host', 'prepared-vm', '--expected-vm-id', identity,
                '--private-symbol-output', str(self.root / 'symbols')]
        for selector, timeout in (('--profile-runtime-model', 1200),
                                  ('--profile-refresh-stages', 600)):
            args = vm.parse_arguments(base + [selector, '--baseline-repetitions', '6'])
            self.assertEqual((args.baseline_repetitions, args.test_timeout_seconds), (6, timeout))
            for changed in (['--baseline-repetitions', '1'],
                            ['--baseline-repetitions', '7'],
                            ['--baseline-repetitions', 'six'],
                            ['--baseline-repetitions', '6', '--prepare-only']):
                with self.subTest(selector=selector, changed=changed), \
                     redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                    vm.parse_arguments(base + [selector, *changed])
            with self.subTest(selector=selector), redirect_stderr(io.StringIO()), \
                 self.assertRaises(SystemExit):
                vm.parse_arguments(['--ssh-host', 'prepared-vm', selector,
                                    '--baseline-repetitions', '6'])
            with self.subTest(selector=selector, reason='missing-symbols'), \
                 redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                vm.parse_arguments(['--ssh-host', 'prepared-vm', '--expected-vm-id', identity,
                                    selector, '--baseline-repetitions', '6'])
        for selector in ([], ['--focused-icon-tests', '--native-test-profile', 'release'],
                         ['--virtual-execution-count', '100', '--virtual-execution-iteration', '1']):
            with self.subTest(selector=selector), redirect_stderr(io.StringIO()), \
                 self.assertRaises(SystemExit):
                vm.parse_arguments(base + selector + ['--baseline-repetitions', '6'])

    @staticmethod
    def write_baseline_symbol_fixture(private_root, bundle, manifest):
        private_root.mkdir(mode=0o700)
        rows = []
        for role, binary in [('application', manifest['application'])] + [
                ('test:' + item['file'], item) for item in manifest['test_binaries']]:
            exe = binary['file']
            pdb = Path(exe).with_suffix('.pdb').name
            measurement = exe + '.measurement.json'
            shutil.copyfile(bundle / exe, private_root / exe)
            (private_root / pdb).write_bytes((exe + '-matching-pdb').encode())
            row = {'role': role, 'exe': exe, 'pdb': pdb, 'measurement': measurement,
                   'executable_sha256': binary['sha256'],
                   'pdb_sha256': vm.sha256(private_root / pdb),
                   'codeview_guid': '4f7eddc7-cf33-b9e9-4c4c-44205044422e',
                   'codeview_age': 1}
            (private_root / measurement).write_text(json.dumps({
                'schema_version': 1, 'executable': {'sha256': row['executable_sha256']},
                'debug_symbols': {'pdb_sha256': row['pdb_sha256'],
                                  'guid': row['codeview_guid'], 'age': row['codeview_age']}}))
            rows.append(row)
        (private_root / 'private-symbols.json').write_text(json.dumps({
            'schema_version': 1, 'source_sha': manifest['source_sha'],
            'source_state': 'clean', 'target': manifest['target'],
            'test_profile': 'release',
            'bundle_manifest_sha256': vm.sha256(bundle / 'bundle.json'),
            'binaries': rows}))

    def test_frozen_private_symbols_reject_added_missing_or_changed_files(self):
        bundle = self.root / 'symbol-bundle'
        bundle.mkdir()
        (bundle / 'bundle.json').write_text('{}')
        (bundle / 'binary.exe').write_bytes(b'one immutable test binary')
        (bundle / 'DarkReNamer.exe').write_bytes(b'one immutable application')
        manifest = {'source_sha': 'b' * 40, 'target': vm.TARGET,
                    'test_binaries': [{'file': 'binary.exe',
                                       'sha256': vm.sha256(bundle / 'binary.exe')}],
                    'application': {'file': 'DarkReNamer.exe',
                                    'sha256': vm.sha256(bundle / 'DarkReNamer.exe')}}
        private = self.root / 'symbol-private'
        self.write_baseline_symbol_fixture(private, bundle, manifest)
        original = {path.name: path.read_bytes() for path in private.iterdir()}
        frozen = vm.frozen_private_symbol_files(
            private, manifest, vm.sha256(bundle / 'bundle.json'))
        self.assertEqual(set(frozen), set(original))
        for name, replacement in (
                ('extra.txt', b'added'), ('binary.pdb', None),
                ('binary.pdb', b'changed'),
                ('binary.exe.measurement.json', b'{"changed":true}'),
                ('private-symbols.json', b'{"changed":true}')):
            with self.subTest(name=name, replacement=replacement):
                path = private / name
                if replacement is None:
                    path.unlink()
                else:
                    path.write_bytes(replacement)
                with self.assertRaises((OSError, RuntimeError, ValueError)):
                    vm.frozen_private_symbol_files(
                        private, manifest, vm.sha256(bundle / 'bundle.json'), frozen)
                if name in original:
                    path.write_bytes(original[name])
                else:
                    path.unlink()

    def test_runtime_model_six_invocations_reuse_one_binary_and_preserve_failure(self):
        for failure in (None, 3, 'drift', 'source-drift', 'pdb-drift', 'receipt-drift'):
            with self.subTest(failure=failure):
                output = self.root / ('runtime-six-' + str(failure))
                args = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                           '--expected-vm-id', '11111111-2222-3333-4444-555555555555',
                                           '--profile-runtime-model', '--baseline-repetitions', '6',
                                           '--private-symbol-output', str(self.root / ('symbols-' + str(failure))),
                                           '--output', str(output)])
                args.acceptance_profile_sha256 = 'a' * 64
                builds, calls, validations = [], [], []
                current_source = {'sha': 'b' * 40}

                def build(_repo, bundle, _tooling, *, runtime_model, private_symbol_output):
                    self.assertTrue(runtime_model)
                    builds.append(bundle)
                    bundle.mkdir()
                    (bundle / 'bundle.json').write_text('{}')
                    (bundle / 'binary.exe').write_bytes(b'one immutable test binary')
                    (bundle / 'DarkReNamer.exe').write_bytes(b'one immutable application')
                    manifest = {'source_sha': 'b' * 40, 'target': vm.TARGET,
                            'test_binaries': [{'name': 'darknamer_app', 'file': 'binary.exe',
                                               'sha256': vm.sha256(bundle / 'binary.exe')}],
                            'application': {'file': 'DarkReNamer.exe',
                                            'sha256': vm.sha256(bundle / 'DarkReNamer.exe')}}
                    self.write_baseline_symbol_fixture(private_symbol_output, bundle, manifest)
                    return manifest

                def controller(attempt, selected, *_unused):
                    calls.append((attempt, vm.sha256(attempt / 'binary.exe')))
                    if failure == len(calls):
                        raise RuntimeError('injected controller failure')
                    if failure == 'drift':
                        (output / 'bundle' / 'binary.exe').write_bytes(b'changed after first copy')
                    if failure == 'source-drift':
                        current_source['sha'] = 'c' * 40
                    if failure == 'pdb-drift':
                        (selected.private_symbol_output / 'binary.pdb').write_bytes(b'changed after first run')
                    if failure == 'receipt-drift':
                        (selected.private_symbol_output / 'private-symbols.json').write_text('{"changed":true}')
                    (attempt / 'result.json').write_text('{}')

                def verify(attempt, manifest, *_unused):
                    validations.append(attempt)
                    self.assertEqual(vm.sha256(attempt / 'binary.exe'),
                                     manifest['test_binaries'][0]['sha256'])
                    return {'status': 'passed', 'test_binary_sha256': manifest['test_binaries'][0]['sha256'],
                            'stdout_sha256': 'c' * 64, 'records': 183}

                with (mock.patch.object(vm, 'prepare_transport', return_value=(output, None, 'pwsh')),
                      mock.patch.object(vm, 'build_bundle', side_effect=build),
                      mock.patch.object(vm, 'clean_source_identity',
                                        side_effect=lambda *_: (REPOSITORY_ROOT, current_source['sha'])),
                      mock.patch.object(vm, 'run_controller', side_effect=controller),
                      mock.patch.object(vm, 'verify_runtime_model_result', side_effect=verify),
                      redirect_stderr(io.StringIO())):
                    self.assertEqual(vm.run_runtime_model_repetitions(REPOSITORY_ROOT, args, None),
                                     int(failure is not None))
                expected_count = 6 if failure is None else 3 if failure == 3 else 1
                self.assertEqual((len(builds), len(calls), len(validations)),
                                 (1, expected_count,
                                  expected_count - (failure in (3, 'source-drift',
                                                               'pdb-drift', 'receipt-drift'))))
                self.assertEqual({digest for _, digest in calls},
                                 {vm.sha256(calls[0][0] / 'binary.exe')})
                attempts = json.loads((output / 'attempts.json').read_text())
                self.assertEqual([row['status'] for row in attempts],
                                 ['passed'] * len(validations) +
                                 (['failed'] if failure is not None else []))
                self.assertEqual((output / 'plan.json').is_file(), True)
                plan = json.loads((output / 'plan.json').read_text())
                if failure != 'receipt-drift':
                    self.assertEqual(plan['private_symbol_receipt_sha256'],
                                     vm.sha256(args.private_symbol_output / 'private-symbols.json'))
                if failure in ('pdb-drift', 'receipt-drift'):
                    self.assertIn('private_symbol_error_type', attempts[-1])
                self.assertEqual(plan['bundle_files_sha256']['bundle.json'],
                                 vm.sha256(output / 'bundle' / 'bundle.json'))
                for row in attempts:
                    self.assertIn('attempt_started_at_utc', row)
                    self.assertIn('attempt_finished_at_utc', row)
                for row in attempts[:len(calls)]:
                    self.assertIn('controller_started_at_utc', row)
                    self.assertIn('controller_finished_at_utc', row)

    def test_refresh_six_invocations_reuse_one_binary_for_both_orders(self):
        output = self.root / 'refresh-six'
        args = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                   '--expected-vm-id', '11111111-2222-3333-4444-555555555555',
                                   '--profile-refresh-stages', '--baseline-repetitions', '6',
                                   '--private-symbol-output', str(self.root / 'refresh-six-symbols'),
                                   '--output', str(output)])
        args.acceptance_profile_sha256 = 'a' * 64
        builds, calls = [], []

        def build(_repo, bundle, _tooling, *, refresh_profile, private_symbol_output):
            self.assertTrue(refresh_profile)
            builds.append(bundle)
            bundle.mkdir()
            (bundle / 'bundle.json').write_text('{}')
            (bundle / 'binary.exe').write_bytes(b'one immutable test binary')
            (bundle / 'DarkReNamer.exe').write_bytes(b'one immutable application')
            manifest = {'source_sha': 'b' * 40, 'target': vm.TARGET,
                    'test_binaries': [{'name': 'darknamer_app', 'file': 'binary.exe',
                                       'sha256': vm.sha256(bundle / 'binary.exe')}],
                    'application': {'file': 'DarkReNamer.exe',
                                    'sha256': vm.sha256(bundle / 'DarkReNamer.exe')}}
            self.write_baseline_symbol_fixture(private_symbol_output, bundle, manifest)
            return manifest

        def controller(attempt, selected, *_unused):
            calls.append((selected.refresh_profile_order, vm.sha256(attempt / 'binary.exe')))
            (attempt / 'result.json').write_text('{}')

        with (mock.patch.object(vm, 'prepare_transport', return_value=(output, None, 'pwsh')),
              mock.patch.object(vm, 'build_bundle', side_effect=build),
              mock.patch.object(vm, 'clean_source_identity',
                                return_value=(REPOSITORY_ROOT, 'b' * 40)),
              mock.patch.object(vm, 'run_controller', side_effect=controller),
              mock.patch.object(vm, 'verify_refresh_profile_result', return_value={'status': 'passed'}),
              redirect_stderr(io.StringIO())):
            self.assertEqual(vm.run_refresh_profile(REPOSITORY_ROOT, args, None), 0)
        self.assertEqual((len(builds), len(calls)), (1, 12))
        self.assertEqual([row[0] for row in calls[:4]],
                         ['hidden-visible', 'visible-hidden', 'visible-hidden', 'hidden-visible'])
        self.assertEqual({row[1] for row in calls}, {vm.sha256(output / 'bundle' / 'binary.exe')})
        attempts = json.loads((output / 'attempts.json').read_text())
        self.assertEqual([row['status'] for row in attempts], ['passed'] * 12)
        self.assertEqual([row['repetition'] for row in attempts],
                         [repetition for repetition in range(1, 7) for _ in range(2)])
        self.assertTrue(all('controller_started_at_utc' in row and
                            'controller_finished_at_utc' in row and
                            'attempt_finished_at_utc' in row for row in attempts))
        plan = json.loads((output / 'plan.json').read_text())
        self.assertEqual(plan['private_symbol_receipt_sha256'],
                         vm.sha256(args.private_symbol_output / 'private-symbols.json'))

    def test_virtual_execution_cli_is_bound_to_source_vm_and_one_workload(self):
        base = ['--ssh-host', 'prepared-vm', '--expected-vm-id',
                '11111111-2222-3333-4444-555555555555']
        selected = vm.parse_arguments(base + [
            '--virtual-execution-count', '1000', '--virtual-execution-iteration', '0'])
        self.assertEqual(selected.test_timeout_seconds, 1200)
        selected.acceptance_profile_sha256 = 'a' * 64
        options = vm.controller_task_arguments(self.root, selected)
        self.assertEqual(options[options.index('-VirtualExecutionCount') + 1], '1000')
        self.assertEqual(options[options.index('-VirtualExecutionIteration') + 1], '0')
        command = vm.controller_invocation(self.root, selected, pwsh='pwsh')
        self.assertEqual(command[command.index('-SuiteTimeoutSeconds') + 1], '1200')
        for invalid in (
            ['--virtual-execution-count', '100'],
            ['--virtual-execution-iteration', '1'],
            ['--virtual-execution-count', '99', '--virtual-execution-iteration', '1'],
            ['--virtual-execution-count', '100', '--virtual-execution-iteration', '6'],
            ['--virtual-execution-count', '100', '--virtual-execution-iteration', '1',
             '--acceptance-profile-id', vm.V1_PROFILE_ID],
            ['--virtual-execution-count', '100', '--virtual-execution-iteration', '1',
             '--profile-refresh-stages'],
            ['--virtual-execution-count', '100', '--virtual-execution-iteration', '1',
             '--focused-refresh-tests', '--native-test-profile', 'release'],
            ['--virtual-execution-count', '100', '--virtual-execution-iteration', '1',
             '--test-timeout-seconds', '1200'],
        ):
            with self.subTest(invalid=invalid), redirect_stderr(io.StringIO()), \
                    self.assertRaises(SystemExit):
                vm.parse_arguments(base + invalid)
        with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                '--virtual-execution-count', '100',
                                '--virtual-execution-iteration', '1'])

    def test_one_shot_diagnostics_forward_private_symbols_before_launch(self):
        private = self.root / 'private-symbols'
        base = ['--ssh-host', 'prepared-vm', '--expected-vm-id',
                '11111111-2222-3333-4444-555555555555', '--private-symbol-output', str(private)]
        for options, expected in (
            (['--virtual-execution-count', '1000', '--virtual-execution-iteration', '0'],
             {'virtual_execution': (1000, 0)}),
            (['--profile-runtime-model'], {'runtime_model': True}),
            (['--focused-icon-tests', '--native-test-profile', 'debug'],
             {'focused_kind': 'icon', 'focused_case': None, 'focused_profile': 'debug'}),
            (['--focused-refresh-tests', '--native-test-profile', 'release'],
             {'focused_kind': 'refresh', 'focused_case': None, 'focused_profile': 'release'}),
        ):
            with self.subTest(options=options), \
                    mock.patch.object(vm, 'prepare_transport', return_value=(self.root, None, 'pwsh')), \
                    mock.patch.object(vm, 'build_bundle', side_effect=RuntimeError('build failed')) as build, \
                    mock.patch.object(vm, 'run_controller') as launch:
                with self.assertRaisesRegex(RuntimeError, 'build failed'):
                    vm.main(REPOSITORY_ROOT, base + options)
                build.assert_called_once_with(REPOSITORY_ROOT, self.root, None,
                                              private_symbol_output=private, **expected)
                launch.assert_not_called()

    def test_diagnostic_controller_failure_cannot_publish_a_success(self):
        for options, verifier, kind in (
            (['--profile-runtime-model'], 'verify_runtime_model_result', None),
            (['--virtual-execution-count', '100', '--virtual-execution-iteration', '1'],
             'verify_virtual_execution_result', None),
            (['--focused-icon-tests', '--native-test-profile', 'debug'],
             'verify_focused_native_result', 'icon'),
            (['--focused-refresh-tests', '--native-test-profile', 'release'],
             'verify_focused_native_result', 'refresh'),
        ):
            for failed in (False, True):
                with self.subTest(options=options, failed=failed):
                    root = self.root / (options[0] + str(failed))
                    root.mkdir()
                    (root / 'bundle.json').write_text('{}')
                    (root / 'result.json').write_text('{"case": 1}')
                    observed = {'status': 'passed', 'records': 183, 'test_profile': 'debug',
                                'passed': 1, 'failed': 0}
                    argv = ['--ssh-host', 'vm', '--expected-vm-id',
                            '11111111-2222-3333-4444-555555555555', *options]
                    failure = subprocess.CalledProcessError(1, ['controller']) if failed else None
                    with mock.patch.object(vm, 'prepare_transport', return_value=(root, None, 'pwsh')), \
                            mock.patch.object(vm, 'build_bundle', return_value={'case': 2}), \
                            mock.patch.object(vm, 'run_controller', side_effect=failure) as execute, \
                            mock.patch.object(vm, verifier, return_value=observed) as verify:
                        model = options[0] == '--profile-runtime-model'
                        if model and failed:
                            with self.assertRaisesRegex(RuntimeError, 'failed after collection'):
                                vm.main(REPOSITORY_ROOT, argv)
                        else:
                            self.assertEqual(vm.main(REPOSITORY_ROOT, argv), int(failed))
                        execute.assert_called_once()
                        self.assertEqual(execute.call_args.args[1].expected_bundle_manifest_sha256,
                                         vm.sha256(root / 'bundle.json'))
                        verify.assert_called_once_with(
                            root, {'case': 2}, {'case': 1}, 'ssh', argv[3],
                            vm.sha256(REPOSITORY_ROOT / 'config/vm-automated-v2.json'),
                            **({'kind': kind} if kind else {}))
                        self.assertEqual((root / 'validation-result.json').exists(), model and not failed)

    def test_virtual_execution_receipt_rejects_incomplete_or_reclassified_runs(self):
        output = self.virtual_execution_output()
        observed = vm.verify_virtual_execution_lines(
            output, source_sha='a' * 40, count=100, iteration=1)
        self.assertEqual(observed['backend_rename_calls'], 100)
        self.assertEqual(observed['journal_prepared_calls'], 100)
        for invalid in (
            output.splitlines()[0] + '\n',
            output.replace('schema_version=1', 'schema_version=0', 1),
            output.replace('vm-durable', 'planning-only', 1),
            output.replace('virtual-execution', 'directional-hosted', 1),
            output.replace('successful_files=100', 'successful_files=99'),
            output.replace('journal_completed_calls=100', 'journal_completed_calls=99'),
            output.replace('backend_rename_calls=100', 'backend_rename_calls=0'),
            output.replace('journal_removed=true', 'journal_removed=false'),
            output.replace('cleanup_us=6000,', ''),
            output + output.splitlines()[1] + '\n',
        ):
            with self.subTest(invalid=invalid[-100:]), self.assertRaises(ValueError):
                vm.verify_virtual_execution_lines(
                    invalid, source_sha='a' * 40, count=100, iteration=1)

    def test_virtual_execution_job_requires_exact_clean_process_lifetime(self):
        row = {'process_lifecycle': {
            'pid': 1234, 'start_time_utc_ticks': '638975000000000000'}}
        job = {'pid': 1234, 'process_start_time_utc_ticks': '638975000000000000',
               'status': 'clean', 'job_empty': True, 'job_closed': True,
               'capture_complete': True, 'had_survivors': False,
               'forced_termination': False, 'active_processes_at_close': 0}
        vm.verify_virtual_execution_job(row, [job])
        for mutation in ({'pid': 4321}, {'forced_termination': True},
                         {'capture_complete': False}, {'active_processes_at_close': 1}):
            with self.subTest(mutation=mutation), self.assertRaisesRegex(ValueError, 'process Job'):
                vm.verify_virtual_execution_job(row, [job | mutation])
        with self.assertRaisesRegex(ValueError, 'process Job'):
            vm.verify_virtual_execution_job(row, [])

    def test_virtual_execution_result_accepts_real_bundle_shape_and_libtest_prefix(self):
        binary = dict(self.artifact('rename_windows_backend-0123456789abcdef.exe', b'backend test'),
                      name='rename_windows_backend')
        runner = self.artifact('windows-vm-guest.ps1', b'guest runner')
        diagnostic = {
            'kind': 'virtual-execution', 'test_profile': 'release',
            'test_name': vm.VIRTUAL_EXECUTION_TEST, 'count': 100, 'iteration': 1,
            'media': 'virtual', 'evidence_class': 'virtual-execution',
            'scope': 'vm-durable', 'variant': 'baseline', 'topology': 'same-parent'}
        manifest = dict(self.manifest, test_binaries=[binary], runner=runner,
                        diagnostic=diagnostic)
        output = ('running 1 test\ntest ' + vm.VIRTUAL_EXECUTION_TEST + ' ... ' +
                  self.virtual_execution_output() + 'ok\n\n' +
                  'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; '
                  '41 filtered out; finished in 0.1s\n')
        stdout = self.output_artifact('virtual.stdout.txt', output.encode())
        stderr = self.output_artifact('virtual.stderr.txt', b'')
        row = dict(binary, test_name=vm.VIRTUAL_EXECUTION_TEST, status='passed',
                   job_cleanup=True, exit_code=0, failure_reason=None,
                   passed=1, failed=0, ignored=0, stdout=stdout, stderr=stderr,
                   process_lifecycle={'pid': 1234, 'start_time_utc_ticks': '638975000000000000'})
        job = {'pid': 1234, 'process_start_time_utc_ticks': '638975000000000000',
               'status': 'clean', 'job_empty': True, 'job_closed': True,
               'capture_complete': True, 'had_survivors': False,
               'forced_termination': False, 'active_processes_at_close': 0}
        result = dict(manifest, status='passed', gui=None, tests=[row],
                      process_job_cleanup=[job], transport={
                          'task_kind': 'core', 'status': 'collected',
                          'guest_cleanup': True, 'raw_cleanup': {}})
        with mock.patch.object(vm, 'verify_controller_cleanup'), \
             mock.patch.object(vm, 'verify_current_anchor_from_bundle'), \
             mock.patch.object(vm, '_verify_v2_result_owned_binding'), \
             mock.patch.object(vm, 'verify_transport_binding'):
            observed = vm.verify_virtual_execution_result(
                self.root, manifest, result, 'ssh', 'a-vm-id', 'b' * 64)
            self.assertEqual(observed['metrics']['verified_files'], 100)
            for mutation in ({'passed': True}, {'exit_code': False}):
                with mock.patch.dict(row, mutation), self.assertRaisesRegex(
                        ValueError, 'test did not finish'):
                    vm.verify_virtual_execution_result(
                        self.root, manifest, result, 'ssh', 'a-vm-id', 'b' * 64)
            stdout['bytes'] -= 1
            with self.assertRaisesRegex(ValueError, 'transcript size'):
                vm.verify_virtual_execution_result(
                    self.root, manifest, result, 'ssh', 'a-vm-id', 'b' * 64)

    def test_focused_icon_cli_selects_one_profile_and_fixed_vm_bounds(self):
        for profile in ('debug', 'release'):
            args = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                       '--focused-icon-tests',
                                       '--native-test-profile', profile])
            self.assertEqual(args.native_test_profile, profile)
            self.assertEqual(args.test_timeout_seconds, 600)
            self.assertEqual((args.desktop_scale, args.desktop_width, args.desktop_height),
                             (100, 1366, 768))
            args.acceptance_profile_sha256 = 'a' * 64
            self.assertIn('-FocusedIconTests', vm.controller_task_arguments(self.root, args))
            command = vm.controller_invocation(self.root, args, pwsh='pwsh')
            self.assertIn('-FocusedIconTests', command)
            self.assertNotIn('-RefreshProfileOrder', command)
            self.assertEqual(command[command.index('-SuiteTimeoutSeconds') + 1], '600')
            for case in vm.FOCUSED_ICON_CASES:
                selected = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                               '--focused-icon-tests',
                                               '--native-test-profile', profile,
                                               '--focused-icon-case', case])
                selected.acceptance_profile_sha256 = 'a' * 64
                self.assertEqual(selected.focused_icon_case, case)
                options = vm.controller_task_arguments(self.root, selected)
                self.assertEqual(options[options.index('-FocusedIconCase') + 1], case)
        for invalid in (
            ['--ssh-host', 'prepared-vm', '--native-test-profile', 'debug'],
            ['--ssh-host', 'prepared-vm', '--focused-icon-tests'],
            ['--ssh-host', 'prepared-vm', '--focused-icon-tests',
             '--native-test-profile', 'release', '--profile-refresh-stages'],
            ['--ssh-host', 'prepared-vm', '--focused-icon-tests',
             '--native-test-profile', 'debug', '--task-kind', 'ui'],
            ['--ssh-host', 'prepared-vm', '--focused-icon-tests',
             '--native-test-profile', 'debug', '--acceptance-profile-id', vm.V1_PROFILE_ID],
            ['--ssh-host', 'prepared-vm', '--focused-icon-tests',
             '--native-test-profile', 'debug', '--test-timeout-seconds', '601'],
            ['--ssh-host', 'prepared-vm', '--focused-icon-case',
             vm.FOCUSED_ICON_CASES[0]],
            ['--ssh-host', 'prepared-vm', '--focused-icon-tests',
             '--native-test-profile', 'debug', '--focused-icon-case', 'arbitrary_test'],
        ):
            with self.subTest(invalid=invalid), redirect_stderr(io.StringIO()), \
                    self.assertRaises(SystemExit):
                vm.parse_arguments(invalid)

    def test_focused_refresh_cli_selects_fixed_cases_and_rejects_mixed_modes(self):
        for profile in ('debug', 'release'):
            args = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                       '--focused-refresh-tests',
                                       '--native-test-profile', profile])
            self.assertEqual(args.test_timeout_seconds, 600)
            self.assertEqual((args.desktop_scale, args.desktop_width, args.desktop_height),
                             (100, 1366, 768))
            args.acceptance_profile_sha256 = 'a' * 64
            command = vm.controller_invocation(self.root, args, pwsh='pwsh')
            self.assertIn('-FocusedRefreshTests', command)
            self.assertEqual(command[command.index('-SuiteTimeoutSeconds') + 1], '600')
            for case in vm.FOCUSED_REFRESH_CASES:
                selected = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                               '--focused-refresh-tests',
                                               '--native-test-profile', profile,
                                               '--focused-refresh-case', case])
                selected.acceptance_profile_sha256 = 'a' * 64
                options = vm.controller_task_arguments(self.root, selected)
                self.assertEqual(options[options.index('-FocusedRefreshCase') + 1], case)
        for invalid in (
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests'],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-case', vm.FOCUSED_REFRESH_CASES[0]],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests',
             '--native-test-profile', 'release', '--focused-refresh-case', 'arbitrary_test'],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests',
             '--native-test-profile', 'release', '--focused-icon-tests'],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests',
             '--native-test-profile', 'release', '--profile-refresh-stages'],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests',
             '--native-test-profile', 'release', '--acceptance-profile-id', vm.V1_PROFILE_ID],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests',
             '--native-test-profile', 'release', '--test-timeout-seconds', '601'],
            ['--ssh-host', 'prepared-vm', '--focused-refresh-tests',
             '--native-test-profile', 'release', '--desktop-scale', '200'],
        ):
            with self.subTest(invalid=invalid), redirect_stderr(io.StringIO()), \
                    self.assertRaises(SystemExit):
                vm.parse_arguments(invalid)

    def test_refresh_profile_passes_share_frozen_bundle_and_stop_on_first_failure(self):
        for failure_pass, expected_statuses in (
                (1, ['failed']), (2, ['passed', 'failed']),
                (None, ['passed', 'passed'])):
            with self.subTest(failure_pass=failure_pass):
                output = self.root / ('diagnostic-' + str(failure_pass))
                args = vm.parse_arguments(['--ssh-host', 'prepared-vm',
                                           '--profile-refresh-stages', '--output', str(output)])
                if failure_pass is None:
                    args.private_symbol_output = self.root / 'refresh-private-symbols'
                args.acceptance_profile_sha256 = 'a' * 64
                calls = []

                def build(_repo, bundle, _tooling, *, refresh_profile, private_symbol_output):
                    self.assertTrue(refresh_profile)
                    self.assertEqual(private_symbol_output, args.private_symbol_output)
                    bundle.mkdir()
                    (bundle / 'bundle.json').write_text('{}')
                    (bundle / 'binary.exe').write_bytes(b'one immutable binary')
                    (bundle / 'DarkReNamer.exe').write_bytes(b'one immutable application')
                    return {'source_sha': 'b' * 40, 'test_binaries': [
                        {'name': 'darknamer_app', 'file': 'binary.exe',
                         'sha256': vm.sha256(bundle / 'binary.exe')}],
                        'application': {'file': 'DarkReNamer.exe',
                                        'sha256': vm.sha256(bundle / 'DarkReNamer.exe')}}

                def controller(attempt, selected, *_unused):
                    calls.append((selected.refresh_profile_order,
                                  vm.sha256(attempt / 'binary.exe'),
                                  vm.sha256(attempt / 'DarkReNamer.exe')))
                    if len(calls) == failure_pass:
                        raise RuntimeError('injected pass failure')

                with (mock.patch.object(vm, 'prepare_transport', return_value=(output, None, 'pwsh')),
                      mock.patch.object(vm, 'build_bundle', side_effect=build),
                      mock.patch.object(vm, 'clean_source_identity',
                                        return_value=(REPOSITORY_ROOT, 'b' * 40)),
                      mock.patch.object(vm, 'run_controller', side_effect=controller),
                      mock.patch.object(vm, 'verify_refresh_profile_result',
                                        return_value={'status': 'passed'}),
                      mock.patch.object(vm, 'read_json_strict', return_value={}),
                      redirect_stderr(io.StringIO())):
                    self.assertEqual(vm.run_refresh_profile(REPOSITORY_ROOT, args, None),
                                     int(failure_pass is not None))
                self.assertEqual([row[0] for row in calls],
                                 list(vm.REFRESH_PROFILE_ORDERS[:len(expected_statuses)]))
                for name, column in (('binary.exe', 1), ('DarkReNamer.exe', 2)):
                    self.assertEqual({row[column] for row in calls},
                                     {vm.sha256(output / 'bundle' / name)})
                attempts = json.loads((output / 'attempts.json').read_text())
                self.assertEqual([row['status'] for row in attempts], expected_statuses)
                self.assertEqual(
                    (output / 'pass-02-visible-hidden').exists(), failure_pass != 1)

    def test_fixed_refresh_profile_result_requires_exact_selection_and_output(self):
        stdout = self.output_artifact('test-001.stdout.txt',
                                      self.refresh_profile_output(v4=True).encode())
        stderr = self.output_artifact('test-001.stderr.txt', b'')
        self.manifest['test_binaries'] = [dict(self.test, name='darknamer_app')]
        self.manifest['runner'] = self.artifact('windows-vm-guest.ps1', b'runner')
        self.manifest['diagnostic'] = {
            'kind': 'profile-refresh-stages', 'test_profile': 'release',
            'test_name': vm.REFRESH_PROFILE_TEST,
            'record_schema_version': 4,
            'orders': list(vm.REFRESH_PROFILE_ORDERS)}
        self.result.update(diagnostic={
            'kind': 'profile-refresh-stages', 'order': 'hidden-visible',
            'test_name': vm.REFRESH_PROFILE_TEST, 'test_profile': 'release',
            'record_schema_version': 4},
            gui=None, tests=[dict(self.test, status='passed', job_cleanup=True,
                                  exit_code=0, passed=1, failed=0, ignored=0,
                                  stdout=stdout, stderr=stderr,
                                  process_lifecycle={'pid': 1234,
                                      'start_time_utc_ticks': '638975000000000000'})],
            process_job_cleanup=[{
                'pid': 1234, 'process_start_time_utc_ticks': '638975000000000000',
                'status': 'clean', 'job_empty': True, 'job_closed': True,
                'capture_complete': True, 'had_survivors': False,
                'forced_termination': False, 'active_processes_at_close': 0}])
        self.result['transport'].update(task_kind='core', status='collected')
        with (mock.patch.object(vm, 'verify_controller_cleanup'),
              mock.patch.object(vm, '_verify_v2_result_owned_binding'),
              mock.patch.object(vm, 'verify_transport_binding')):
            observed = vm.verify_refresh_profile_result(
                self.root, self.manifest, self.result, 'hidden-visible',
                'ssh', None, 'a' * 64)
            self.assertEqual(observed['filtered_out'], 3)
            self.assertEqual(observed['scenarios'], 12)
            extra = self.output_artifact(
                'extra.stdout.txt', b'test other ... ok\n' + self.refresh_profile_output(v4=True).encode())
            row = self.result['tests'][0]
            for target, mutation, error in (
                    (self.result, {'schema_version': True}, 'selection'),
                    (row, {'exit_code': False}, 'incomplete'),
                    (row, {'passed': True}, 'incomplete'),
                    (row, {'ignored': 0.0}, 'incomplete'),
                    (row, {'stdout': extra}, 'exact ignored test')):
                with self.subTest(field=list(mutation)), mock.patch.dict(target, mutation), \
                        self.assertRaisesRegex(ValueError, error):
                    vm.verify_refresh_profile_result(
                        self.root, self.manifest, self.result, 'hidden-visible',
                        'ssh', None, 'a' * 64)
            original_job = copy.deepcopy(self.result['process_job_cleanup'][0])
            for mutation in ({'pid': 4321},
                             {'process_start_time_utc_ticks': '638975000000000001'},
                             {'job_closed': False}, {'forced_termination': True}):
                self.result['process_job_cleanup'][0] = original_job | mutation
                with self.subTest(job=mutation), self.assertRaisesRegex(ValueError, 'process Job'):
                    vm.verify_refresh_profile_result(
                        self.root, self.manifest, self.result, 'hidden-visible',
                        'ssh', None, 'a' * 64)
            self.result['process_job_cleanup'] = []
            with self.assertRaisesRegex(ValueError, 'process Job'):
                vm.verify_refresh_profile_result(
                    self.root, self.manifest, self.result, 'hidden-visible',
                    'ssh', None, 'a' * 64)
            self.result['process_job_cleanup'] = [original_job]
            for wrong in (None, 3):
                self.manifest['diagnostic']['record_schema_version'] = wrong
                with self.assertRaisesRegex(ValueError, 'fixed optimized test bundle'):
                    vm.verify_refresh_profile_result(
                        self.root, self.manifest, self.result, 'hidden-visible',
                        'ssh', None, 'a' * 64)
            self.manifest['diagnostic']['record_schema_version'] = 4
            self.result['diagnostic']['record_schema_version'] = 3
            with self.assertRaisesRegex(ValueError, 'fixed diagnostic selection'):
                vm.verify_refresh_profile_result(
                    self.root, self.manifest, self.result, 'hidden-visible',
                    'ssh', None, 'a' * 64)
            self.result['diagnostic']['record_schema_version'] = 4
            self.result['tests'][0]['ignored'] = 1
            with self.assertRaisesRegex(ValueError, 'incomplete'):
                vm.verify_refresh_profile_result(
                    self.root, self.manifest, self.result, 'hidden-visible',
                    'ssh', None, 'a' * 64)

    def test_focused_icon_result_preserves_passed_and_failed_counts(self):
        self.manifest['test_binaries'] = [dict(self.test, name='darknamer_app')]
        self.manifest['runner'] = self.artifact('windows-vm-guest.ps1', b'runner')
        diagnostic = {'kind': 'focused-icon-tests', 'test_profile': 'debug',
                      'test_filter': vm.FOCUSED_ICON_FILTER,
                      'test_names': [vm.FOCUSED_ICON_FILTER + case
                                     for case in vm.FOCUSED_ICON_CASES]}
        self.manifest['diagnostic'] = diagnostic
        def case_row(index, *, failed=False):
            name = diagnostic['test_names'][index]
            outcome = 'FAILED' if failed else 'ok'
            return dict(self.test, test_name=name,
                        status='failed' if failed else 'passed', job_cleanup=True,
                        exit_code=101 if failed else 0,
                        passed=0 if failed else 1, failed=1 if failed else 0,
                        ignored=0, failure_reason='test_failed' if failed else None,
                        stdout=self.output_artifact('focused-%d.stdout.txt' % index, (
                            'running 1 test\ntest ' + name + ' ... {"kind":"case"}\n' +
                            ('FAILED\n' if failed else 'ok\n') +
                            'test result: ' + outcome + '. ' +
                            ('0 passed; 1 failed' if failed else '1 passed; 0 failed') +
                            '; 0 ignored; 0 measured; 357 filtered out; '
                            'finished in 0.01s\n').encode()),
                        stderr=self.output_artifact('focused-%d.stderr.txt' % index, b''))
        self.result.update(diagnostic=diagnostic, gui=None,
                           tests=[case_row(index) for index in range(4)])
        self.result['transport'].update(task_kind='core', status='collected')
        with (mock.patch.object(vm, 'verify_controller_cleanup'),
              mock.patch.object(vm, '_verify_v2_result_owned_binding'),
              mock.patch.object(vm, 'verify_transport_binding')):
            observed = vm.verify_focused_icon_result(
                self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.assertEqual((observed['status'], observed['passed'], observed['failed']),
                             ('passed', 4, 0))
            self.result['tests'] = [case_row(0), case_row(1, failed=True)]
            self.result['status'] = 'failed'
            observed = vm.verify_focused_icon_result(
                self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.assertEqual((observed['status'], observed['passed'], observed['failed']),
                             ('failed', 1, 1))
            self.result['tests'][0]['job_cleanup'] = False
            with self.assertRaisesRegex(ValueError, 'job cleanup'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'][0]['job_cleanup'] = True
            self.result['tests'][1]['sha256'] = 'b' * 64
            with self.assertRaisesRegex(ValueError, 'artifact'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'][1]['sha256'] = self.test['sha256']
            self.result['tests'][1]['failed'] = None
            with self.assertRaisesRegex(ValueError, 'counts'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'][1]['failed'] = True
            with self.assertRaisesRegex(ValueError, 'counts'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'][1] = case_row(1, failed=True)
            self.result['tests'][1]['stdout'] = self.output_artifact(
                'focused-1.stdout.txt', b'no libtest summary\n')
            with self.assertRaisesRegex(ValueError, 'unique libtest summary'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'] = [case_row(0), case_row(2, failed=True)]
            with self.assertRaisesRegex(ValueError, 'artifact, counts'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'] = [case_row(0)]
            self.result['status'] = 'passed'
            with self.assertRaisesRegex(ValueError, 'did not finish'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.result['tests'] = [case_row(0), case_row(1, failed=True), case_row(2)]
            self.result['status'] = 'failed'
            with self.assertRaisesRegex(ValueError, 'execution status'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)
            self.manifest['diagnostic']['test_names'].reverse()
            self.result['diagnostic'] = self.manifest['diagnostic']
            with self.assertRaisesRegex(ValueError, 'bundle is invalid'):
                vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)

    def test_focused_refresh_result_requires_ordered_isolated_cases_and_v2_cleanup(self):
        self.manifest['test_binaries'] = [dict(self.test, name='darknamer_app')]
        self.manifest['runner'] = self.artifact('windows-vm-guest.ps1', b'runner')
        names = [vm.FOCUSED_REFRESH_FILTER + case for case in vm.FOCUSED_REFRESH_CASES]
        diagnostic = {'kind': 'focused-refresh-tests', 'test_profile': 'release',
                      'test_filter': vm.FOCUSED_REFRESH_FILTER, 'test_names': names}
        self.manifest['diagnostic'] = diagnostic

        def row(index, *, failed=False):
            name = names[index]
            summary = ('FAILED. 0 passed; 1 failed' if failed else 'ok. 1 passed; 0 failed')
            return dict(self.test, test_name=name,
                        status='failed' if failed else 'passed', job_cleanup=True,
                        exit_code=101 if failed else 0, passed=0 if failed else 1,
                        failed=1 if failed else 0, ignored=0,
                        failure_reason='test_failed' if failed else None,
                        stdout=self.output_artifact('refresh-%d.stdout.txt' % index, (
                            'running 1 test\ntest ' + name + ' ... ' +
                            ('FAILED' if failed else 'ok') + '\n' +
                            'test result: ' + summary +
                            '; 0 ignored; 0 measured; 300 filtered out; finished in 0.01s\n'
                        ).encode()),
                        stderr=self.output_artifact('refresh-%d.stderr.txt' % index, b''))

        self.result.update(diagnostic=diagnostic, gui=None,
                           tests=[row(index) for index in range(4)])
        self.result['transport'].update(task_kind='core', status='collected')
        with (mock.patch.object(vm, 'verify_controller_cleanup') as cleanup,
              mock.patch.object(vm, '_verify_v2_result_owned_binding') as binding,
              mock.patch.object(vm, 'verify_transport_binding')):
            def verify():
                return vm.verify_focused_refresh_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)

            observed = verify()
            self.assertEqual((observed['status'], observed['passed']), ('passed', 4))
            cleanup.assert_called_once()
            binding.assert_called_once()
            self.result['tests'] = [row(0), row(1, failed=True)]
            self.result['status'] = 'failed'
            self.assertEqual((verify()['status'], verify()['failed']), ('failed', 1))
            self.result['tests'] = [row(0), row(2, failed=True)]
            with self.assertRaisesRegex(ValueError, 'artifact, counts'):
                verify()
            self.result['tests'] = [row(0), row(1), row(2), row(3)]
            self.result['status'] = 'passed'
            self.result['tests'][0]['stdout']['bytes'] = vm.REFRESH_PROFILE_OUTPUT_MAXIMUM_BYTES + 1
            with self.assertRaisesRegex(ValueError, 'output exceeds'):
                verify()
            self.result['tests'][0]['stdout']['bytes'] = (
                self.root / self.result['tests'][0]['stdout']['file']).stat().st_size
            self.result['transport']['guest_cleanup'] = False
            with self.assertRaisesRegex(ValueError, 'Focused native transport'):
                verify()

    def test_single_focused_icon_case_requires_exact_name_and_one_execution(self):
        case = vm.FOCUSED_ICON_CASES[2]
        name = vm.FOCUSED_ICON_FILTER + case
        diagnostic = {'kind': 'focused-icon-tests', 'test_profile': 'release',
                      'test_filter': vm.FOCUSED_ICON_FILTER, 'test_name': name}
        self.manifest.update(
            test_binaries=[dict(self.test, name='darknamer_app')],
            runner=self.artifact('windows-vm-guest.ps1', b'runner'),
            diagnostic=diagnostic)
        self.result.update(diagnostic=diagnostic, gui=None, tests=[dict(
            self.test, test_name=name, status='passed', job_cleanup=True, exit_code=0,
            passed=1, failed=0, ignored=0,
            stdout=self.output_artifact('single.stdout.txt', (
                'running 1 test\ntest ' + name + ' ... ok\n'
                'test result: ok. 1 passed; 0 failed; 0 ignored; '
                '0 measured; 357 filtered out; finished in 0.01s\n').encode()),
            stderr=self.output_artifact('single.stderr.txt', b''))])
        self.result['transport'].update(task_kind='core', status='collected')
        with (mock.patch.object(vm, 'verify_controller_cleanup'),
              mock.patch.object(vm, '_verify_v2_result_owned_binding'),
              mock.patch.object(vm, 'verify_transport_binding')):
            def verify():
                return vm.verify_focused_icon_result(
                    self.root, self.manifest, self.result, 'ssh', None, 'a' * 64)

            self.assertEqual((verify()['status'], verify()['passed']), ('passed', 1))
            wrong_name = vm.FOCUSED_ICON_FILTER + vm.FOCUSED_ICON_CASES[0]
            self.result['tests'][0]['stdout'] = self.output_artifact(
                'single.stdout.txt', (
                    'running 1 test\ntest ' + wrong_name + ' ... ok\n'
                    'test result: ok. 1 passed; 0 failed; 0 ignored; '
                    '0 measured; 357 filtered out; finished in 0.01s\n').encode())
            with self.assertRaisesRegex(ValueError, 'selection or test counts'):
                verify()
            self.result['tests'][0].update(passed=2, failed=0)
            self.result['tests'][0]['stdout'] = self.output_artifact(
                'single.stdout.txt', (
                    'running 2 tests\ntest ' + name + ' ... ok\n'
                    'test ' + wrong_name + ' ... ok\n'
                    'test result: ok. 2 passed; 0 failed; 0 ignored; '
                    '0 measured; 356 filtered out; finished in 0.01s\n').encode())
            with self.assertRaisesRegex(ValueError, 'selection or test counts'):
                verify()
            self.result['tests'][0].update(status='failed', exit_code=101,
                                           passed=0, failed=1,
                                           failure_reason='test_failed')
            self.result['status'] = 'failed'
            self.result['tests'][0]['stdout'] = self.output_artifact(
                'single.stdout.txt', (
                    'running 1 test\ntest ' + name + ' ... {"kind":"case"}\n'
                    'thread panicked at date assertion\nFAILED\n'
                    'test result: FAILED. 0 passed; 1 failed; 0 ignored; '
                    '0 measured; 357 filtered out; finished in 0.01s\n').encode())
            observed = verify()
            self.assertEqual((observed['status'], observed['passed'], observed['failed']),
                             ('failed', 0, 1))
            self.manifest['diagnostic']['test_name'] = vm.FOCUSED_ICON_FILTER + 'not_allowed'
            self.result['diagnostic'] = self.manifest['diagnostic']
            with self.assertRaisesRegex(ValueError, 'bundle is invalid'):
                verify()

    def powershell_function(self, name):
        pwsh = shutil.which('pwsh')
        if pwsh is None:
            self.skipTest('PowerShell 7 is unavailable')
        manifest = json.loads((REPOSITORY_ROOT / 'config/tooling-bundle.json').read_bytes())
        controller_roles = {
            'powershell-controller-contracts', 'powershell-controller-transport',
            'powershell-controller-poll', 'powershell-controller-rescue',
        }
        controllers = [str(REPOSITORY_ROOT / row['source']) for row in manifest['modules']
                       if row['role'] in controller_roles]
        self.assertEqual(len(controllers), len(controller_roles))
        command = r'''
            $functionName = $env:VM_RUNNER_FUNCTION
            $functions = @(foreach ($controller in ($env:VM_RUNNER_CONTROLLER | ConvertFrom-Json)) {
                $tokens = $null
                $parseErrors = $null
                $ast = [Management.Automation.Language.Parser]::ParseFile(
                    $controller, [ref]$tokens, [ref]$parseErrors)
                if ($parseErrors.Count -ne 0) { throw 'Controller has PowerShell parse errors.' }
                $ast.FindAll({
                    param($node)
                    $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                        $node.Name -ceq $functionName
                }, $true)
            })
            if ($functions.Count -ne 1) { throw 'Expected exactly one matching function.' }
            $functions[0].Extent.Text
        '''
        completed = subprocess.run(
            [pwsh, '-NoLogo', '-NoProfile', '-NonInteractive', '-Command',
             command], check=True, capture_output=True, text=True, timeout=20,
            env={**os.environ, 'VM_RUNNER_CONTROLLER': json.dumps(controllers),
                 'VM_RUNNER_FUNCTION': name})
        return completed.stdout

    def test_rescue_poll_requires_terminal_task_after_result_document(self):
        function = self.powershell_function('Resolve-ObserverTaskPollState')
        cases = [
            {'result_status': 'passed', 'task_state': 'Ready', 'task_result': 0,
             'registered_ticks': 100, 'last_run_ticks': 100},
            {'result_status': 'failed', 'task_state': 'Running', 'task_result': 1,
             'registered_ticks': 100, 'last_run_ticks': 101},
            {'result_status': 'passed', 'task_state': 'Ready', 'task_result': 0,
             'registered_ticks': 100, 'last_run_ticks': 101},
            {'result_status': 'passed', 'task_state': 'Ready', 'task_result': 3221225786,
             'registered_ticks': 100, 'last_run_ticks': 101},
            {'result_status': None, 'task_state': 'Ready', 'task_result': 7,
             'registered_ticks': 100, 'last_run_ticks': 101},
        ]
        script = function + r'''
            $cases = $env:VM_RUNNER_CASES | ConvertFrom-Json
            @($cases | ForEach-Object {
                Resolve-ObserverTaskPollState -Label Rescue `
                    -ResultStatus $_.result_status `
                    -TaskState $_.task_state `
                    -TaskResult $_.task_result `
                    -RegisteredLastRunTimeTicks $_.registered_ticks `
                    -LastRunTimeTicks $_.last_run_ticks
            }) | ConvertTo-Json -Compress -Depth 4
        '''
        completed = subprocess.run(
            [shutil.which('pwsh'), '-NoLogo', '-NoProfile', '-NonInteractive',
             '-Command', script], check=True, capture_output=True, text=True,
            timeout=20, env={**os.environ, 'VM_RUNNER_CASES': json.dumps(
                cases, separators=(',', ':'))})
        observed = json.loads(completed.stdout)
        self.assertEqual([row['terminal'] for row in observed],
                         [False, False, True, True, True])
        self.assertEqual(
            [(row['result_status'], row['task_state'], row['task_result'],
              row['last_run_time_ticks'])
             for row in observed],
            [(row['result_status'], row['task_state'], row['task_result'],
              row['last_run_ticks'])
             for row in cases[:-1]] + [('', 'Ready', 7, 101)])

    def test_observer_poll_requires_new_terminal_task_generation(self):
        function = self.powershell_function('Resolve-ObserverTaskPollState')
        cases = [
            {'result_status': None, 'task_state': 'Ready', 'task_result': 0,
             'registered_ticks': 100, 'last_run_ticks': 100},
            {'result_status': None, 'task_state': 'Running', 'task_result': 267009,
             'registered_ticks': 100, 'last_run_ticks': 101},
            {'result_status': 'passed', 'task_state': 'Ready', 'task_result': 0,
             'registered_ticks': 100, 'last_run_ticks': 101},
            {'result_status': 'failed', 'task_state': 'Ready',
             'task_result': 3221225786,
             'registered_ticks': 100, 'last_run_ticks': 101},
        ]
        script = function + r'''
            $cases = $env:VM_RUNNER_CASES | ConvertFrom-Json
            @($cases | ForEach-Object {
                Resolve-ObserverTaskPollState `
                    -ResultStatus $_.result_status `
                    -TaskState $_.task_state `
                    -TaskResult $_.task_result `
                    -RegisteredLastRunTimeTicks $_.registered_ticks `
                    -LastRunTimeTicks $_.last_run_ticks
            }) | ConvertTo-Json -Compress -Depth 4
        '''
        completed = subprocess.run(
            [shutil.which('pwsh'), '-NoLogo', '-NoProfile', '-NonInteractive',
             '-Command', script], check=True, capture_output=True, text=True,
            timeout=20, env={**os.environ, 'VM_RUNNER_CASES': json.dumps(
                cases, separators=(',', ':'))})
        observed = json.loads(completed.stdout)
        self.assertEqual([row['terminal'] for row in observed],
                         [False, False, True, True])
        self.assertEqual([row['task_result'] for row in observed],
                         [0, 267009, 0, 3221225786])

    def test_ui_timeout_fails_before_stream_move_or_inventory(self):
        controller = (SCRIPT_ROOT / 'modules/powershell/controller-entry.psm1').read_text()
        branch_start = controller.index(
            "if ($acceptance) {", controller.index("$transport.status = 'copying'"))
        branch_end = controller.index("\n    elseif ($recovery) {", branch_start)
        acceptance = controller[branch_start:branch_end]
        registration = acceptance.index(
            r"$registered = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop"
        )
        start = acceptance.index(r"Start-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop")
        poll_info = acceptance.index(
            r"$info = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop", start)
        poll_task = acceptance.index(
            r"$task = Get-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop", poll_info)
        terminal_info = acceptance.index(
            r"$terminalInfo = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop", poll_task)
        result = acceptance.index(
            'Get-Content -LiteralPath $file', terminal_info)
        poll_guard = acceptance.index('if ($null -ne $pollFailure) {', result)
        original_failure = acceptance.index(
            'Invoke-AcceptancePollFailureRescue', poll_guard)
        first_copy = acceptance.index(
            'Copy-Item -LiteralPath $guestOutputPath', poll_guard)
        inventory = acceptance.index('$inventory = @(', poll_guard)
        self.assertLess(registration, start)
        self.assertLess(poll_info, poll_task)
        self.assertLess(poll_task, terminal_info)
        self.assertLess(terminal_info, result)
        self.assertLess(poll_guard, original_failure)
        self.assertLess(original_failure, first_copy)
        self.assertLess(original_failure, inventory)
        self.assertIn(
            '-RegisteredLastRunTimeTicks '
            '$acceptanceEngine.registered_last_run_time_ticks', acceptance)
        self.assertIn("$state = Wait-ObserverTaskTerminal -TimeoutSeconds $SuiteTimeoutSeconds", acceptance)
        wait = self.powershell_function('Wait-ObserverTaskTerminal')
        after_read = wait.index('if ((Get-ObserverPollTick) -ge $deadline)', wait.index('$state = & $Poll'))
        self.assertLess(after_read, wait.index('if ($state.terminal) { return $state }'))
        self.assertNotIn('exit_code = [int]$state.task_result', acceptance)

    def test_observer_failure_rescue_quiesces_before_snapshot_and_rethrows_original(self):
        function = self.powershell_function('Invoke-AcceptancePollFailureRescue')
        script = r'''
            $script:events = [Collections.Generic.List[string]]::new()
            function Stop-AcceptanceObserverTaskForRescue {
                $script:events.Add('stop')
                if ($env:VM_RUNNER_CASE -ceq 'stop-failure') {
                    throw 'stop-failure'
                }
            }
            function Test-AcceptanceRestoreSnapshot {
                param($Session, $GuestRoot, $Leaf)
                $script:events.Add('snapshot:' + $Leaf)
                return $env:VM_RUNNER_CASE -notin @('snapshot-absent', 'stop-failure')
            }
            function Invoke-AcceptanceTextScaleRescue {
                $script:events.Add('text-rescue')
                if ($env:VM_RUNNER_CASE -ceq 'rescue-failure') {
                    throw 'text-rescue-failure'
                }
            }
            function Invoke-AcceptanceHighContrastRescue {
                $script:events.Add('high-contrast-rescue')
            }
        ''' + function + r'''
            $output = $env:VM_RUNNER_OUTPUT
            $errorPath = Join-Path $output 'observer-rescue-error.txt'
            Remove-Item -LiteralPath $errorPath -Force -ErrorAction SilentlyContinue
            $caught = $null
            try {
                Invoke-AcceptancePollFailureRescue `
                    -Session ([pscustomobject]@{}) `
                    -GuestRoot 'C:\owned-root' `
                    -DesktopSid 'S-1-5-21-fixture' `
                    -DesktopSessionId 7 `
                    -TaskName 'DarkReNamerTests-00000000000000000000000000000000' `
                    -TestTimeoutSeconds 60 `
                    -SuiteTimeoutSeconds 120 `
                    -ObserverSha256 ('a' * 64) `
                    -BundleRecords @([pscustomobject]@{file='bundle.json';sha256=('b' * 64)}) `
                    -InputManifestSha256 ('c' * 64) `
                    -TextScalePercent $(if ($env:VM_RUNNER_CASE -ceq 'pair-text') { 150 } else { 100 }) `
                    -AcceptanceMode $(if ($env:VM_RUNNER_CASE -in @('pair-text', 'pair-high-contrast')) {
                        'appearance-pair'
                    } elseif ($env:VM_RUNNER_CASE -ceq 'high-contrast') {
                        'current-dpi'
                    } else { 'text-scale' }) `
                    -Appearance 'system' `
                    -HighContrast ($env:VM_RUNNER_CASE -in @('high-contrast', 'pair-high-contrast')) `
                    -HostOutputRoot $output `
                    -OriginalFailure ([InvalidOperationException]::new('original-poll'))
            } catch {
                $caught = $_.Exception.Message
            }
            [ordered]@{
                events = $script:events.ToArray()
                caught = $caught
                rescue_error = if (Test-Path -LiteralPath $errorPath) {
                    Get-Content -LiteralPath $errorPath -Raw
                } else { $null }
            } | ConvertTo-Json -Compress
        '''
        cases = {}
        for case in ('stop-failure', 'snapshot-absent', 'text-scale',
                     'high-contrast', 'pair-text', 'pair-high-contrast', 'rescue-failure'):
            with self.subTest(case=case):
                completed = subprocess.run(
                    [shutil.which('pwsh'), '-NoLogo', '-NoProfile', '-NonInteractive',
                     '-Command', script], check=True, capture_output=True, text=True,
                    timeout=20, env={**os.environ, 'VM_RUNNER_CASE': case,
                                     'VM_RUNNER_OUTPUT': str(self.root)})
                cases[case] = json.loads(completed.stdout)
        self.assertEqual(cases['stop-failure']['events'], ['stop'])
        self.assertIn('stop-failure', cases['stop-failure']['rescue_error'])
        self.assertEqual(cases['snapshot-absent']['events'],
                         ['stop', 'snapshot:text-scale-snapshot.json'])
        self.assertIsNone(cases['snapshot-absent']['rescue_error'])
        self.assertEqual(cases['text-scale']['events'],
                         ['stop', 'snapshot:text-scale-snapshot.json', 'text-rescue'])
        self.assertEqual(cases['high-contrast']['events'],
                         ['stop', 'snapshot:high-contrast-restore.json',
                          'high-contrast-rescue'])
        self.assertEqual(cases['pair-text']['events'],
                         ['stop', 'snapshot:text-scale-snapshot.json', 'text-rescue'])
        self.assertEqual(cases['pair-high-contrast']['events'],
                         ['stop', 'snapshot:high-contrast-restore.json', 'high-contrast-rescue'])
        self.assertEqual(cases['rescue-failure']['events'],
                         ['stop', 'snapshot:text-scale-snapshot.json', 'text-rescue'])
        self.assertIn('text-rescue-failure', cases['rescue-failure']['rescue_error'])
        for row in cases.values():
            self.assertEqual(row['caught'], 'original-poll')

    def test_observer_failure_quiescence_is_exact_bounded_and_fail_closed(self):
        function = self.powershell_function('Stop-AcceptanceObserverTaskForRescue')
        stop = function.index(r"Stop-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop")
        ready = function.index("$taskState -ceq 'Ready'", stop)
        owned = function.index('$ownedObserverProcesses.Count -eq 0', ready)
        timeout = function.index('timed out while stopping the original observer task', owned)
        retire = function.index('Remove-DrVmRegisteredTask -Name $name -Required -Quiescent', timeout)
        controller = (SCRIPT_ROOT / 'modules/powershell/controller-entry.psm1').read_text()
        removal = controller.split('function global:Remove-DrVmRegisteredTask', 1)[1].split(
            'function global:Register-DrVmTask', 1)[0]
        unregister = removal.index(
            r"Unregister-ScheduledTask -TaskName $Name -TaskPath '\' -Confirm:$false -ErrorAction Stop")
        absence = removal.index('Get-ScheduledTask -ErrorAction Stop | Where-Object TaskName -ieq $Name',
                                unregister)
        self.assertLess(function.index('Assert-DrVmRegisteredTask $name'), stop)
        self.assertLess(removal.index('Assert-DrVmRegisteredTask $Name'), unregister)
        self.assertLess(absence, removal.index('$global:DrVmTaskBinding = $null'))
        self.assertLess(stop, ready)
        self.assertLess(ready, owned)
        self.assertLess(owned, timeout)
        self.assertLess(timeout, retire)
        self.assertLess(unregister, absence)
        for fragment in (
                'Get-CimInstance Win32_Process -ErrorAction Stop',
                "@('cmd.exe', 'pwsh.exe')", '$line.IndexOf($observerToken',
                '(Get-DrVmCommandLineArguments -CommandLine $line) -icontains $observerPath',
                "Join-Path $trustedRoot 'windows-vm-acceptance.ps1'",
                '[Math]::Min(60, $timeout)'):
            self.assertIn(fragment, function)
        self.assertNotIn('$rootToken', function)
        self.assertNotIn('-ErrorAction SilentlyContinue\n            Unregister-ScheduledTask',
                         function)

    def test_recovery_timeout_fails_before_stream_move_or_inventory(self):
        controller = (SCRIPT_ROOT / 'modules/powershell/controller-entry.psm1').read_text()
        branch_start = controller.index(
            "elseif ($recovery) {", controller.index("$transport.status = 'copying'"))
        branch_end = controller.index("\n    else {", branch_start)
        recovery = controller[branch_start:branch_end]
        registration = recovery.index(
            r"$registered = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop"
        )
        start = recovery.index(r"Start-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop")
        poll_info = recovery.index(
            r"$info = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop", start
        )
        poll_task = recovery.index(
            r"$task = Get-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop", poll_info
        )
        terminal_info = recovery.index(
            r"$terminalInfo = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop", poll_task)
        poll_guard = recovery.index('if ($null -ne $pollFailure) {', terminal_info)
        original_failure = recovery.index('throw $pollFailure', poll_guard)
        first_copy = recovery.index(
            'Copy-Item -LiteralPath $guestOutputPath', poll_guard)
        inventory = recovery.index('$inventory = @(', poll_guard)
        self.assertLess(registration, start)
        self.assertLess(poll_info, poll_task)
        self.assertLess(poll_task, terminal_info)
        self.assertLess(poll_guard, original_failure)
        self.assertLess(original_failure, first_copy)
        self.assertLess(original_failure, inventory)
        self.assertIn(
            '-RegisteredLastRunTimeTicks '
            '$recoveryEngine.registered_last_run_time_ticks', recovery)
        self.assertIn('if ($state.terminal) { break }', recovery)
        self.assertNotIn('exit_code = [int]$state.task_result', recovery)

    def candidate_evidence(self):
        metadata = {
            'release_handoff': self.artifact('release-handoff.json', b'{"validated":true}'),
            'run_metadata': self.artifact('candidate-run.json', b'{"id":1}'),
            'artifact_metadata': self.artifact('candidate-artifact.json', b'{"id":2}'),
        }
        harness = {
            'source_sha': 'b' * 40,
            'source_state': 'clean',
            'launcher': self.artifact('test-windows-vm.py', b'launcher'),
            'controller': self.artifact('run-windows-vm-tests.ps1', b'controller'),
            'runner': self.artifact('windows-vm-guest.ps1', b'runner'),
            'observers': {
                'ui': self.artifact('windows-vm-acceptance.ps1', b'ui observer'),
                'recovery': self.artifact(
                    'windows-vm-recovery-acceptance.ps1', b'recovery observer'),
            },
            'validators': {
                'release_handoff': self.artifact('validate-release-handoff.ps1', b'handoff'),
                'candidate_metadata': self.artifact(
                    'validate-release-candidate-metadata.ps1', b'metadata'),
                'binary_measurement': self.artifact('measure-windows-binary.ps1', b'measure'),
            },
        }
        product = {
            'source_sha': 'a' * 40,
            'source_state': 'clean',
            'candidate': {
                'workflow_run': '10', 'run_attempt': '1', 'artifact_id': '20',
                'artifact_name': 'DarkReNamer-dry-run-10-1-windows',
                'origin_authentication': 'pending-hosted',
            },
            'application': self.app,
            'provenance': metadata,
        }
        manifest = {
            'schema_version': 2, 'lane': 'candidate-gui-only', 'target': vm.TARGET,
            'product': product, 'harness': harness, 'test_binaries': [],
        }
        digest = self.result['gui']['flow']['before_content_sha256']
        identity = self.result['gui']['flow']['before_file_identity_sha256']
        def checkpoint(phase, source, destination):
            def file_row(name):
                return {
                    'name': name, 'kind': 'file', 'bytes': 12,
                    'content_sha256': digest,
                    'file_identity_sha256': identity,
                }
            entries = []
            if source:
                entries.append(file_row('vm-flow-source.txt'))
            if destination:
                entries.append(file_row('vm-confirmed-vm-flow-source.txt'))
            return {
                'phase': phase,
                'fixture_entries': entries,
                'journal_entries': [],
            }
        candidate_result = json.loads(json.dumps(self.result))
        for key in ('source_sha', 'source_state'):
            candidate_result.pop(key)
        candidate_result.update(
            schema_version=2, lane='candidate-gui-only',
            product=json.loads(json.dumps(product)),
            harness=json.loads(json.dumps(harness)),
            tests=[])
        candidate_result['gui']['flow']['input_mode'] = 'uia-functional'
        candidate_result['gui']['flow']['checkpoints'] = [
            checkpoint('initial', True, False),
            checkpoint('after_cancel', True, False),
            checkpoint('after_apply', False, True),
            checkpoint('post_close', False, True),
        ]
        foreground = {
            'hwnd': 100, 'process_id': 200, 'session_id': 1,
            'window_class': 'DarkReNamerWindow',
        }
        candidate_result['gui']['flow']['foreground_observations'] = []
        for label, hwnd, window_class in (
                ('production rename preview', 100, 'DarkReNamerWindow'),
                ('apply confirmation dialog', 101, '#32770')):
            observed = dict(foreground, hwnd=hwnd, window_class=window_class)
            candidate_result['gui']['flow']['foreground_observations'].append({
                'label': label, 'target_hwnd': hwnd, 'initial': dict(observed),
                'uia_set_focus': 'not_attempted', 'set_foreground_window': None,
                'final': dict(observed), 'capture_complete': dict(observed),
                'capture_change': None,
            })
        candidate_result['gui'].update(
            window_handle=100, process_id=200, session_id=1,
            window_class='DarkReNamerWindow',
            exit_code=0,
            foreground_activation={
                'initial': dict(foreground), 'uia_set_focus': 'not_attempted',
                'set_foreground_window': None, 'final': dict(foreground),
                'capture_change': None,
            })
        candidate_result['transport']['runner_engine'] = {
            'executable': 'C:\\Program Files\\PowerShell\\7\\pwsh.exe',
            'version': '7.4.0', 'edition': 'Core', 'effective_policy': 'RemoteSigned',
        }
        return manifest, candidate_result

    def assert_arguments_rejected(self, arguments):
        with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            vm.parse_arguments(arguments)

    def candidate_build_inputs(self, suffix=''):
        repo = REPOSITORY_ROOT
        product_source = self.root / ('product-source' + suffix)
        handoff = self.root / ('handoff' + suffix)
        product_source.mkdir()
        handoff.mkdir()
        for name in vm.HANDOFF_FILES:
            (handoff / name).write_bytes(('fixture ' + name).encode())
        exe = handoff / 'DarkReNamer.exe'
        exe.write_bytes(b'exact candidate bytes')
        executable_hash = hashlib.sha256(exe.read_bytes()).hexdigest()
        (handoff / 'release-handoff.json').write_text(json.dumps({
            'schema_version': 2,
            'source_sha': 'a' * 40,
            'workflow_run': '10',
            'workflow_attempt': '1',
            'package_layout': 'portable-windows-x64-v1',
            'executable': {'filename': 'DarkReNamer.exe', 'sha256': executable_hash},
        }))
        run_metadata = self.root / ('run' + suffix + '.json')
        artifact_metadata = self.root / ('artifact' + suffix + '.json')
        run_metadata.write_text(json.dumps({
            'id': 10, 'run_attempt': 1, 'event': 'workflow_dispatch',
            'status': 'completed', 'conclusion': 'success', 'head_branch': 'master',
            'head_sha': 'a' * 40, 'path': '.github/workflows/release.yaml',
        }))
        artifact_metadata.write_text(json.dumps({
            'id': 20, 'name': 'DarkReNamer-dry-run-10-1-windows', 'expired': False,
            'workflow_run': {'id': 10, 'head_branch': 'master', 'head_sha': 'a' * 40},
        }))
        args = SimpleNamespace(
            candidate_source_root=product_source,
            candidate_handoff_root=handoff,
            candidate_run_metadata=run_metadata,
            candidate_artifact_metadata=artifact_metadata,
            candidate_source_sha='a' * 40,
            candidate_workflow_run='10', candidate_run_attempt='1',
            candidate_artifact_id='20', candidate_executable_sha256=executable_hash,
        )
        return repo, product_source, handoff, run_metadata, artifact_metadata, args

    def test_complete_native_evidence(self):
        self.assertTrue(self.verify())

    def test_missing_binary_is_not_a_pass(self):
        self.result['tests'] = []
        with self.assertRaisesRegex(ValueError, 'missing'):
            self.verify()

    def test_candidate_gui_only_evidence_is_distinct_from_default_tests(self):
        manifest, result = self.candidate_evidence()
        self.assertTrue(vm.verify_result(self.root, manifest, result))
        result['tests'] = [dict(self.result['tests'][0])]
        with self.assertRaisesRegex(ValueError, 'unexpected test binaries'):
            vm.verify_result(self.root, manifest, result)

    def test_candidate_transport_requires_bound_vm_identity_proof(self):
        identity = '12345678-1234-5678-9abc-1234567890ab'
        manifest, result = self.candidate_evidence()
        result['transport']['vm_id'] = identity
        with self.assertRaisesRegex(ValueError, 'identity binding'):
            vm.verify_result(self.root, manifest, result, 'ssh', identity)
        result['transport'].update(
            vm_identity_kind='hyper-v-guest-parameters-virtual-machine-id-v1',
            vm_identity_sha256=hashlib.sha256(identity.encode()).hexdigest())
        self.assertTrue(vm.verify_result(self.root, manifest, result, 'ssh', identity))
        result['transport']['vm_identity_sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'identity binding'):
            vm.verify_result(self.root, manifest, result, 'ssh', identity)

    def test_candidate_metadata_and_executable_mismatches_are_rejected(self):
        manifest, result = self.candidate_evidence()
        result['product']['candidate']['artifact_id'] = '21'
        with self.assertRaisesRegex(ValueError, 'candidate binding'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        manifest['product']['application']['sha256'] = 'f' * 64
        result['product']['application']['sha256'] = 'f' * 64
        with self.assertRaisesRegex(ValueError, 'digest mismatch'):
            vm.verify_result(self.root, manifest, result)

    def test_candidate_observer_digest_mismatch_is_rejected(self):
        manifest, result = self.candidate_evidence()
        manifest['harness']['observers']['ui']['sha256'] = 'f' * 64
        result['harness']['observers']['ui']['sha256'] = 'f' * 64
        with self.assertRaisesRegex(ValueError, 'digest mismatch'):
            vm.verify_result(self.root, manifest, result)

    def test_candidate_observer_results_and_recovery_inventory_are_bound(self):
        manifest, _ = self.candidate_evidence()
        identity = '12345678-1234-5678-9abc-1234567890ab'
        identity_hash = hashlib.sha256(identity.encode()).hexdigest()
        ui_result = {
            'schema_version': 2, 'lane': 'candidate-gui-only',
            'product': json.loads(json.dumps(manifest['product'])),
            'harness': json.loads(json.dumps(manifest['harness'])),
            'observer_role': 'ui',
            'application': json.loads(json.dumps(manifest['product']['application'])),
            'runner_sha256': manifest['harness']['runner']['sha256'],
            'acceptance_script_sha256': manifest['harness']['observers']['ui']['sha256'],
            'status': 'review_required',
        }
        self.assertTrue(vm.verify_observer_result(
            manifest, ui_result, 'ui', manifest['harness']['observers']['ui']['sha256']))
        ui_result['observer_role'] = 'recovery'
        with self.assertRaisesRegex(ValueError, 'provenance or role'):
            vm.verify_observer_result(
                manifest, ui_result, 'ui', manifest['harness']['observers']['ui']['sha256'])

        output = self.root / 'observer-output'
        session = output / 'recovery-acceptance-fixture'
        session.mkdir(parents=True)
        recovery_result = {
            'schema_version': 2, 'lane': 'candidate-gui-only',
            'product': json.loads(json.dumps(manifest['product'])),
            'harness': json.loads(json.dumps(manifest['harness'])),
            'observer_role': 'recovery',
            'application': json.loads(json.dumps(manifest['product']['application'])),
            'runner_sha256': manifest['harness']['runner']['sha256'],
            'observer': json.loads(json.dumps(
                manifest['harness']['observers']['recovery'])),
            'status': 'passed',
        }
        summary = session / 'summary.json'
        summary.write_text(json.dumps(recovery_result))
        (self.root / 'bundle.json').write_text(json.dumps(manifest))
        relative = 'recovery-acceptance-fixture/summary.json'
        inventory = {
            'schema_version': 1, 'task_kind': 'recovery',
            'observer_role': 'recovery',
            'bundle_manifest_sha256': vm.sha256(self.root / 'bundle.json'),
            'observer': manifest['harness']['observers']['recovery'],
            'summary_file': relative,
            'files': [{
                'file': relative, 'bytes': summary.stat().st_size,
                'sha256': vm.sha256(summary),
            }],
        }
        (output / 'recovery-inventory.json').write_text(json.dumps(inventory))
        (output / 'transport.json').write_text(json.dumps({
            'kind': 'ssh', 'task_kind': 'recovery', 'host_platform': 'Unix',
            'status': 'collected', 'guest_cleanup': True,
            'raw_cleanup': clean_controller_cleanup(),
            'vm_id': identity,
            'vm_identity_kind': 'hyper-v-guest-parameters-virtual-machine-id-v1',
            'vm_identity_sha256': identity_hash,
            'observer_process': {'state': 'exited', 'exit_code': 0},
            'recovery_engine': {
                'version': '7.4.0', 'edition': 'Core',
                'effective_policy': 'RemoteSigned',
            },
        }))
        self.assertEqual(
            vm.verify_recovery_inventory(output, manifest, 'ssh', identity)['status'],
            'passed')
        (output / 'protected-anchor-closure.json').write_text('{}')
        with self.assertRaisesRegex(ValueError, 'not complete'):
            vm.verify_recovery_inventory(output, manifest, 'ssh', identity)
        (output / 'protected-anchor-closure.json').unlink()
        transport_path = output / 'transport.json'
        valid_transport = json.loads(transport_path.read_text())
        for version in ('7.3.9', '8', '7.4.malformed', '7.4-preview.1', '', None, 7.4):
            invalid_transport = json.loads(json.dumps(valid_transport))
            invalid_transport['recovery_engine']['version'] = version
            transport_path.write_text(json.dumps(invalid_transport))
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, 'engine version'):
                vm.verify_recovery_inventory(output, manifest, 'ssh', identity)
        for field, value in (
                ('vm_id', 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee'),
                ('vm_id', None),
                ('vm_identity_kind', None),
                ('vm_identity_sha256', '0' * 64)):
            with self.subTest(field=field, value=value):
                invalid_transport = dict(valid_transport)
                if value is None:
                    invalid_transport.pop(field)
                else:
                    invalid_transport[field] = value
                transport_path.write_text(json.dumps(invalid_transport))
                with self.assertRaisesRegex(ValueError, 'identity binding'):
                    vm.verify_recovery_inventory(output, manifest, 'ssh', identity)
        invalid_transport = dict(valid_transport, kind='powershell_direct')
        transport_path.write_text(json.dumps(invalid_transport))
        with self.assertRaisesRegex(ValueError, 'transport binding'):
            vm.verify_recovery_inventory(output, manifest, 'ssh', identity)
        transport_path.write_text(json.dumps(valid_transport))
        inventory['files'][0]['bytes'] = True
        (output / 'recovery-inventory.json').write_text(json.dumps(inventory))
        with self.assertRaisesRegex(ValueError, 'file row'):
            vm.verify_recovery_inventory(output, manifest, 'ssh', identity)
        inventory['files'][0]['bytes'] = summary.stat().st_size
        for relative_path in ('fixture/NUL.txt', 'fixture/trailing.'):
            with self.subTest(relative_path=relative_path):
                inventory['files'][0]['file'] = relative_path
                (output / 'recovery-inventory.json').write_text(json.dumps(inventory))
                with self.assertRaisesRegex(ValueError, 'relative path'):
                    vm.verify_recovery_inventory(output, manifest, 'ssh', identity)

    def test_recovery_inventory_requires_valid_v3_protected_anchor_closure(self):
        manifest, _ = self.candidate_evidence()
        bundle = self.root / 'bundle.json'
        bundle.write_text(json.dumps(manifest))
        identity = '12345678-1234-5678-9abc-1234567890ab'
        profile_sha256 = 'a' * 64
        cleanup = clean_controller_cleanup_v3_protected(
            profile_sha256=profile_sha256,
            source_sha=manifest['harness']['source_sha'],
            bundle_sha256=vm.sha256(bundle), vm_id=identity)
        owned = cleanup['owned_resource_evidence']
        output = self.root / 'v3-recovery-output'
        session = output / 'recovery-acceptance-fixture'
        session.mkdir(parents=True)
        result = {
            'schema_version': 2, 'lane': 'candidate-gui-only',
            'product': manifest['product'], 'harness': manifest['harness'],
            'observer_role': 'recovery',
            'application': manifest['product']['application'],
            'runner_sha256': manifest['harness']['runner']['sha256'],
            'observer': manifest['harness']['observers']['recovery'],
            'status': 'passed',
            'process_job_cleanup': owned['process_job_cleanup'],
            'observer_lifecycle': owned['task_execution']['observer_lifecycle'],
        }
        summary = session / 'summary.json'
        summary.write_text(json.dumps(result))
        relative = 'recovery-acceptance-fixture/summary.json'
        (output / 'recovery-inventory.json').write_text(json.dumps({
            'schema_version': 1, 'task_kind': 'recovery',
            'observer_role': 'recovery',
            'bundle_manifest_sha256': vm.sha256(bundle),
            'observer': manifest['harness']['observers']['recovery'],
            'summary_file': relative,
            'files': [{'file': relative, 'bytes': summary.stat().st_size,
                       'sha256': vm.sha256(summary)}],
        }))
        final_anchor = dict(owned['protected_anchor'],
                            PSComputerName='fixture-host',
                            RunspaceId='12345678-1234-5678-9abc-1234567890ab',
                            PSShowComputerName=True)
        transport = {
            'kind': 'ssh', 'task_kind': 'recovery', 'host_platform': 'Unix',
            'status': 'collected', 'guest_cleanup': True,
            'raw_cleanup': cleanup, 'vm_id': identity,
            'vm_identity_kind': 'hyper-v-guest-parameters-virtual-machine-id-v1',
            'vm_identity_sha256': hashlib.sha256(identity.encode()).hexdigest(),
            'observer_process': {'state': 'exited', 'exit_code': 0},
            'recovery_engine': {'version': '7.4.0', 'edition': 'Core',
                                'effective_policy': 'RemoteSigned'},
            'protected_anchor_final': final_anchor,
        }
        (output / 'transport.json').write_text(json.dumps(transport))
        closure = output / 'protected-anchor-closure.json'
        closure.write_text(json.dumps(final_anchor))
        self.assertEqual(vm.verify_recovery_inventory(
            output, manifest, 'ssh', identity, profile_id=vm.V2_PROFILE_ID,
            profile_sha256=profile_sha256)['status'], 'passed')

        def verify():
            return vm.verify_recovery_inventory(
                output, manifest, 'ssh', identity, profile_id=vm.V2_PROFILE_ID,
                profile_sha256=profile_sha256)

        closure.unlink()
        with self.assertRaisesRegex(ValueError, 'not complete'):
            verify()
        closure.write_text('{"schema_version":3,"schema_version":3}')
        with self.assertRaisesRegex(ValueError, 'duplicate field'):
            verify()
        closure.write_text('x' * (1024 * 1024 + 1))
        with self.assertRaisesRegex(ValueError, 'ordinary bounded file'):
            verify()
        closure.write_text(json.dumps(dict(final_anchor, source_sha='f' * 40)))
        with self.assertRaisesRegex(ValueError, 'trusted final transport'):
            verify()
        forged = dict(final_anchor, source_sha='f' * 40)
        (output / 'transport.json').write_text(json.dumps(dict(
            transport, protected_anchor_final=forged)))
        with self.assertRaisesRegex(ValueError, 'trusted final transport'):
            verify()
        wrong_source_cleanup = clean_controller_cleanup_v3_protected(
            profile_sha256=profile_sha256, source_sha='f' * 40,
            bundle_sha256=vm.sha256(bundle), vm_id=identity)
        wrong_source_final = dict(wrong_source_cleanup['owned_resource_evidence'][
            'protected_anchor'], PSComputerName='fixture-host',
            RunspaceId='12345678-1234-5678-9abc-1234567890ab',
            PSShowComputerName=True)
        (output / 'transport.json').write_text(json.dumps(dict(
            transport, raw_cleanup=wrong_source_cleanup,
            protected_anchor_final=wrong_source_final)))
        closure.write_text(json.dumps(wrong_source_final))
        with self.assertRaisesRegex(ValueError, 'authenticated source'):
            verify()
        (output / 'transport.json').write_text(json.dumps(transport))
        closure.write_text(json.dumps(final_anchor))
        extra = output / 'unexpected-extra.json'
        extra.write_text('{}')
        with self.assertRaisesRegex(ValueError, 'not complete'):
            verify()
        extra.unlink()
        inventory_path = output / 'recovery-inventory.json'
        valid_inventory = json.loads(inventory_path.read_text())
        with_closure_row = json.loads(json.dumps(valid_inventory))
        with_closure_row['files'].append({
            'file': closure.name, 'bytes': closure.stat().st_size,
            'sha256': vm.sha256(closure),
        })
        inventory_path.write_text(json.dumps(with_closure_row))
        with self.assertRaisesRegex(ValueError, 'controller-owned'):
            verify()
        inventory_path.write_text(json.dumps(valid_inventory))
        closure.unlink()
        closure.symlink_to(summary)
        with self.assertRaisesRegex(ValueError, 'linked file'):
            verify()

    def test_recovery_inventory_stops_before_hashing_over_aggregate_limit(self):
        manifest, _ = self.candidate_evidence()
        output = self.root / 'aggregate-output'
        output.mkdir()
        (self.root / 'bundle.json').write_text(json.dumps(manifest))
        bundle_hash = vm.sha256(self.root / 'bundle.json')
        rows = []
        for index in range(5):
            path = output / ('item-' + str(index) + '.bin')
            path.touch()
            os.truncate(path, 128 * 1024 * 1024)
            rows.append({
                'file': path.name, 'bytes': path.stat().st_size,
                'sha256': 'a' * 64,
            })
        (output / 'recovery-inventory.json').write_text(json.dumps({
            'schema_version': 1, 'task_kind': 'recovery',
            'observer_role': 'recovery',
            'bundle_manifest_sha256': bundle_hash,
            'observer': manifest['harness']['observers']['recovery'],
            'summary_file': 'item-0.bin', 'files': rows,
        }))
        hashed = []

        def fake_sha256(path):
            path = Path(path)
            hashed.append(path)
            return bundle_hash if path.name == 'bundle.json' else 'a' * 64

        with mock.patch.object(vm, 'sha256', side_effect=fake_sha256), \
                self.assertRaisesRegex(ValueError, 'aggregate size'):
            vm.verify_recovery_inventory(
                output, manifest, 'ssh', '12345678-1234-5678-9abc-1234567890ab')
        self.assertNotIn(output / 'item-4.bin', hashed)

    def test_ui_observer_input_is_frozen_and_duplicate_keys_are_rejected(self):
        manifest, _ = self.candidate_evidence()
        source = self.root / 'ui-input.json'
        source.write_text('{"schema_version":1,"run_id":"fixture"}')
        prepared = vm.prepare_observer_inputs(
            self.root, manifest,
            SimpleNamespace(task_kind='ui', acceptance_manifest=source))
        self.assertEqual(prepared['output'], self.root / 'observer-output')
        self.assertEqual(
            (self.root / 'acceptance-input.json').read_bytes(), source.read_bytes())
        with tempfile.TemporaryDirectory() as directory:
            duplicate_root = Path(directory)
            for name in ('windows-vm-acceptance.ps1',
                         'windows-vm-recovery-acceptance.ps1'):
                (duplicate_root / name).write_bytes((self.root / name).read_bytes())
            duplicate = duplicate_root / 'ui-input.json'
            duplicate.write_text('{"schema_version":1,"schema_version":1}')
            with self.assertRaisesRegex(ValueError, 'duplicate field'):
                vm.prepare_observer_inputs(
                    duplicate_root, manifest,
                    SimpleNamespace(task_kind='ui', acceptance_manifest=duplicate))

    def test_candidate_checkpoints_recompute_disk_identity_and_journal_state(self):
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['checkpoints'][2]['fixture_entries'][0]['file_identity_sha256'] = 'f' * 64
        with self.assertRaisesRegex(ValueError, 'preserve content and identity'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['checkpoints'][3]['journal_entries'] = [{
            'name': 'active.drj', 'kind': 'file', 'bytes': 1,
        }]
        with self.assertRaisesRegex(ValueError, 'journal residue'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['checkpoints'][1]['fixture_entries'].append({
            'name': 'unexpected.txt', 'kind': 'file', 'bytes': 1,
            'content_sha256': 'd' * 64, 'file_identity_sha256': 'e' * 64,
        })
        with self.assertRaisesRegex(ValueError, 'filename is invalid'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['checkpoints'][0]['journal_entries'] = [
            {'name': 'runtime.lock', 'kind': 'file', 'bytes': 0},
            {'name': 'runtime.lock', 'kind': 'file', 'bytes': 0},
        ]
        with self.assertRaisesRegex(ValueError, 'runtime lock inventory'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['checkpoints'][0]['journal_entries'] = [
            {'name': 'runtime.lock', 'kind': 'file', 'bytes': 1},
        ]
        with self.assertRaisesRegex(ValueError, 'runtime lock inventory'):
            vm.verify_result(self.root, manifest, result)

    def test_candidate_summary_and_exit_must_match_raw_evidence(self):
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['before_content_sha256'] = 'f' * 64
        result['gui']['flow']['after_content_sha256'] = 'f' * 64
        with self.assertRaisesRegex(ValueError, 'contradicts raw checkpoints'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['cancellation_source_present'] = False
        with self.assertRaisesRegex(ValueError, 'disk state is invalid'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['gui']['exit_code'] = True
        with self.assertRaisesRegex(ValueError, 'exit code'):
            vm.verify_result(self.root, manifest, result)

    def test_candidate_flow_foreground_is_bound_to_target_process_session_and_class(self):
        mutations = (
            ('target_hwnd', 999, 'target'),
            ('final.hwnd', 999, 'target'),
            ('final.process_id', 999, 'process'),
            ('final.session_id', 9, 'session'),
            ('final.window_class', 'OtherWindow', 'class'),
        )
        for field, value, message in mutations:
            with self.subTest(field=field):
                manifest, result = self.candidate_evidence()
                observation = result['gui']['flow']['foreground_observations'][0]
                if field.startswith('final.'):
                    observation['final'][field.split('.', 1)[1]] = value
                else:
                    observation[field] = value
                with self.assertRaisesRegex(ValueError, message):
                    vm.verify_result(self.root, manifest, result)

    def test_candidate_flow_foreground_activation_types_are_strict(self):
        for field, value in (
                ('uia_set_focus', True),
                ('set_foreground_window', 1),
                ('initial.hwnd', True),
                ('initial.process_id', True),
                ('initial.session_id', True),
                ('initial.window_class', 7)):
            with self.subTest(field=field):
                manifest, result = self.candidate_evidence()
                observation = result['gui']['flow']['foreground_observations'][0]
                if field.startswith('initial.'):
                    observation['initial'][field.split('.', 1)[1]] = value
                else:
                    observation[field] = value
                with self.assertRaisesRegex(ValueError, 'foreground'):
                    vm.verify_result(self.root, manifest, result)

    def test_candidate_flow_capture_completion_requires_unchanged_bound_window(self):
        mutations = (
            ('hwnd', 999), ('process_id', 999), ('session_id', 9),
            ('window_class', 'OtherWindow'), ('hwnd', True),
            ('process_id', True), ('session_id', True), ('window_class', 7),
        )
        for field, value in mutations:
            with self.subTest(field=field, value=value):
                manifest, result = self.candidate_evidence()
                observation = result['gui']['flow']['foreground_observations'][0]
                observation['capture_complete'][field] = value
                with self.assertRaisesRegex(ValueError, 'foreground'):
                    vm.verify_result(self.root, manifest, result)
        for missing in (False, True):
            with self.subTest(missing=missing):
                manifest, result = self.candidate_evidence()
                observation = result['gui']['flow']['foreground_observations'][0]
                if missing:
                    del observation['capture_complete']
                else:
                    observation['capture_complete'] = None
                with self.assertRaisesRegex(ValueError, 'foreground'):
                    vm.verify_result(self.root, manifest, result)

    def test_candidate_malformed_raw_rows_fail_with_bounded_validation_errors(self):
        manifest, result = self.candidate_evidence()
        result['gui']['flow']['checkpoints'][0]['fixture_entries'] = [None]
        with self.assertRaisesRegex(ValueError, 'file shape'):
            vm.verify_result(self.root, manifest, result)
        manifest, result = self.candidate_evidence()
        result['tests'] = [None]
        with self.assertRaisesRegex(ValueError, 'unexpected test binaries'):
            vm.verify_result(self.root, manifest, result)

    def test_strict_json_rejects_duplicate_keys_and_keeps_boolean_distinct(self):
        duplicate = self.root / 'duplicate.json'
        duplicate.write_text('{"schema_version":2,"schema_version":1}')
        with self.assertRaisesRegex(ValueError, 'duplicate field'):
            vm.read_json_strict(duplicate)
        boolean = self.artifact('boolean.json', b'{"bytes":true}')
        self.assertIs(vm.read_json_strict(self.root / boolean['file'])['bytes'], True)

    def test_strict_json_rejects_input_over_its_bound_before_parsing(self):
        oversized = self.root / 'oversized.json'
        oversized.write_bytes(b'{} ')
        with self.assertRaisesRegex(ValueError, 'size bound'):
            vm.read_json_strict(oversized, maximum_bytes=2)

    def test_duplicate_binary_is_rejected(self):
        self.result['tests'] *= 2
        with self.assertRaises(ValueError):
            self.verify()

    def test_source_binding_cannot_be_reused(self):
        self.result['source_sha'] = 'b' * 40
        with self.assertRaisesRegex(ValueError, 'binding'):
            self.verify()

    def test_native_reader_replays_authenticated_snapshots(self):
        gui = self.result['gui']
        gui['screenshot'] = dict(self.artifact('main-workbench.png', self.png_bytes()), width=64, height=48)
        for flow in [gui['flow'], *(entry['flow'] for entry in gui['language_checks']['flows'])]:
            for shot in flow['screenshots']:
                data = self.png_bytes(shot['width'], shot['height'])
                shot.update(self.output_artifact(shot['file'], data))

        with vm.native_evidence_reader(REPOSITORY_ROOT) as reader:
            def verify():
                return vm.verify_result(self.root, self.manifest, self.result, reader=reader)

            self.assertTrue(verify())
            row = self.result['tests'][0]
            row['exit_code'] = False
            self.assertFalse(verify())
            row['exit_code'] = 0
            record = row['stdout']
            row['stdout'] = self.output_artifact('other.log', b'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out;\n')
            with self.assertRaisesRegex(ValueError, 'filter'):
                verify()
            row['stdout'] = record
            shot = gui['language_checks']['flows'][0]['flow']['screenshots'][0]
            shot['bytes'] += 1
            with self.assertRaisesRegex(ValueError, 'byte count'):
                verify()
            shot['bytes'] -= 1
            shot['width'] += 1
            with self.assertRaisesRegex(ValueError, 'dimensions'):
                verify()
            shot['width'] -= 1
            malformed = bytearray(self.png_bytes(shot['width'], shot['height']))
            malformed[-13] ^= 1  # IDAT CRC alone, with matching recorded file digest.
            shot.update(self.output_artifact(shot['file'], malformed))
            with self.assertRaisesRegex(ValueError, 'PNG structure'):
                verify()
        self.assertFalse(reader.exists())

    def test_native_reader_rejects_ambiguous_chunks_and_overflow(self):
        def chunk(kind, payload):
            return (struct.pack('>I', len(payload)) + kind + payload +
                    struct.pack('>I', zlib.crc32(kind + payload)))

        image = self.png_bytes()
        header, data, end = image[:33], image[33:-12], image[-12:]
        note = chunk(b'tEXt', b'key\0value')
        with vm.native_evidence_reader(REPOSITORY_ROOT) as reader:
            self.assertEqual(vm.native_response(reader, 'png', header + note * 4093 + data + end),
                             b'64 48\n')
            for invalid in (
                header + note * 4094 + data + end,
                header + end,
                header + chunk(b'IDAT', b'') + note + data + end,
                header + chunk(b'ABCD', b'') + data + end,
                image + b'extra',
                image[:-1],
                header + chunk(b'tRNS', b'') + data + end,
            ):
                with self.subTest(length=len(invalid)), self.assertRaisesRegex(ValueError, 'PNG structure'):
                    vm.native_response(reader, 'png', invalid)
            for width, height in ((0, 1), (1, 16385), (10001, 10000), (0xffffffff, 0xffffffff)):
                ihdr = chunk(b'IHDR', struct.pack('>II', width, height) + image[24:29])
                with self.assertRaisesRegex(ValueError, 'dimensions'):
                    vm.native_response(reader, 'language', image[:8] + ihdr + data + end)

    def test_native_snapshot_rejects_replaced_file_before_read(self):
        original = self.root / 'tests.stdout.log'
        other = self.root / 'other-output.log'
        other.write_bytes(original.read_bytes())
        open_file = os.open
        with mock.patch.object(os, 'open', side_effect=lambda path, flags: open_file(other, flags)):
            with self.assertRaisesRegex(ValueError, 'changed during admission'):
                vm.ordinary_snapshot(original, 4096, 'VM test output')

    def test_native_evidence_rust_contracts(self):
        binary = self.root / ('tests.exe' if os.name == 'nt' else 'tests')
        subprocess.run(['rustc', '--edition=2024', '-Dwarnings', '--test',
                        str(SCRIPT_ROOT / 'native_evidence.rs'), '-o', str(binary)],
                       cwd=REPOSITORY_ROOT, check=True)
        subprocess.run([str(binary)], check=True)

    def test_native_evidence_sources_must_match_before_compilation(self):
        scripts = self.root / 'scripts'
        scripts.mkdir(exist_ok=True)
        for name in vm.NATIVE_READER_SOURCES:
            shutil.copyfile(SCRIPT_ROOT / name, scripts / name)
        for name in vm.NATIVE_READER_SOURCES:
            with self.subTest(name=name), mock.patch.object(subprocess, 'run') as run:
                (scripts / name).write_bytes(b'changed')
                with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                    with vm.native_evidence_reader(self.root):
                        self.fail('changed reader was compiled')
                run.assert_not_called()
                shutil.copyfile(SCRIPT_ROOT / name, scripts / name)

    def test_native_response_never_falls_back_after_failure(self):
        row = {'status': 'passed'}
        data = (self.root / 'tests.stdout.log').read_bytes()
        for code, output in [(1, b''), (0, b'ok 3 0 1 0\nextra'), (0, b'ok 2 0 1 0\n')]:
            with self.subTest(code=code, output=output), mock.patch.object(
                    subprocess, 'run', return_value=subprocess.CompletedProcess([], code, output, b'')):
                with self.assertRaises(ValueError):
                    vm.libtest_summary(data, self.test, row, Path('reader'))

    def test_changed_log_is_rejected(self):
        (self.root / 'tests.stdout.log').write_text('changed')
        self.result['tests'][0]['stdout']['bytes'] = len(b'changed')
        with self.assertRaisesRegex(ValueError, 'digest'):
            self.verify()

    def test_false_test_count_is_rejected(self):
        self.result['tests'][0]['passed'] = 100
        with self.assertRaisesRegex(ValueError, 'counts'):
            self.verify()

    def test_failed_libtest_outcome_is_not_a_pass(self):
        self.result['tests'][0]['stdout'] = self.output_artifact('tests.stdout.log', b'test result: FAILED. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s\n')
        self.assertFalse(self.verify())

    def test_suite_budget_skips_keep_a_valid_failed_result_row(self):
        self.result['status'] = 'failed'
        row = self.result['tests'][0]
        row.update(
            status='failed',
            job_cleanup=True,
            exit_code=None,
            passed=None,
            failed=None,
            ignored=None,
            failure_reason='suite_output_limit_exceeded',
            stdout=self.output_artifact('tests.stdout.log', b''),
            stderr=self.output_artifact('tests.stderr.log', b''),
        )
        self.assertFalse(self.verify())

    def test_process_jobs_must_be_empty_and_closed_before_pass(self):
        self.result['tests'][0]['job_cleanup'] = False
        self.assertFalse(self.verify())
        self.result['tests'][0]['job_cleanup'] = True
        self.result['gui']['job_cleanup'] = False
        self.assertFalse(self.verify())

    def test_missing_output_is_reported_as_collection_failure(self):
        (self.root / self.result['tests'][0]['stdout']['file']).unlink()
        with self.assertRaisesRegex(ValueError, 'not collected as an ordinary file'):
            self.verify()

    def test_test_output_size_and_aggregate_bounds_are_verified(self):
        stdout = self.result['tests'][0]['stdout']
        stdout['bytes'] += 1
        with self.assertRaisesRegex(ValueError, 'recorded byte count'):
            self.verify()
        stdout['bytes'] -= 1
        with mock.patch.object(
                vm, 'TEST_OUTPUT_CHANNEL_MAXIMUM_BYTES', stdout['bytes'] - 1):
            with self.assertRaisesRegex(ValueError, 'size bound'):
                self.verify()
        with mock.patch.object(
                vm, 'TEST_OUTPUT_AGGREGATE_MAXIMUM_BYTES', stdout['bytes'] - 1):
            with self.assertRaisesRegex(ValueError, 'size bound'):
                self.verify()

    def test_gui_artifact_binding_is_verified(self):
        self.result['gui']['sha256'] = 'b' * 64
        with self.assertRaisesRegex(ValueError, 'GUI result'):
            self.verify()

    def test_production_gui_flow_is_required(self):
        self.result['gui']['flow'] = {}
        with self.assertRaisesRegex(ValueError, 'missing or invalid'):
            self.verify()
        self.result['gui']['flow'] = None
        with self.assertRaisesRegex(ValueError, 'missing or invalid'):
            self.verify()

    def test_failed_production_gui_flow_is_not_a_pass(self):
        self.result['gui']['flow']['diagnostic'] = self.artifact('gui-flow-error.txt', b'fixture error')
        self.result['gui']['flow']['status'] = 'failed'
        self.assertFalse(self.verify())

    def test_production_gui_flow_is_bound_to_application_artifact(self):
        self.result['gui']['flow']['application_sha256'] = 'b' * 64
        with self.assertRaisesRegex(ValueError, 'application artifact'):
            self.verify()

    def test_production_gui_flow_requires_cancel_and_confirmed_disk_states(self):
        self.result['gui']['flow']['cancellation_destination_present'] = True
        with self.assertRaisesRegex(ValueError, 'disk state'):
            self.verify()

    def test_production_gui_flow_requires_content_identity_and_journal_cleanup(self):
        self.result['gui']['flow']['after_content_sha256'] = 'd' * 64
        with self.assertRaisesRegex(ValueError, 'content preservation'):
            self.verify()
        self.result['gui']['flow']['after_content_sha256'] = 'c' * 64
        self.result['gui']['flow']['after_file_identity_sha256'] = 'f' * 64
        with self.assertRaisesRegex(ValueError, 'identity preservation'):
            self.verify()
        self.result['gui']['flow']['after_file_identity_sha256'] = 'e' * 64
        self.result['gui']['flow']['journal_residue_count'] = 1
        with self.assertRaisesRegex(ValueError, 'journal residue'):
            self.verify()

    def test_production_gui_flow_rejects_raw_device_identity(self):
        self.result['gui']['flow']['before_file_identity'] = '1234abcd:0123456789abcdef'
        with self.assertRaisesRegex(ValueError, 'raw device identity'):
            self.verify()

    def test_production_gui_flow_rejects_missing_or_changed_screenshot(self):
        screenshots = self.result['gui']['flow']['screenshots']
        self.result['gui']['flow']['screenshots'] = screenshots[:1]
        with self.assertRaisesRegex(ValueError, 'screenshots are incomplete'):
            self.verify()
        self.result['gui']['flow']['screenshots'] = screenshots
        (self.root / screenshots[0]['file']).write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'digest'):
            self.verify()

    def test_cleanup_requires_a_boolean_success(self):
        self.result['transport']['guest_cleanup'] = {'value': False}
        self.assertFalse(self.verify())

    def test_controller_cleanup_evidence_is_required_when_cleanup_passes(self):
        self.result['transport'].pop('raw_cleanup')
        with self.assertRaises(ValueError):
            self.verify()

    def test_transport_binding_is_verified(self):
        self.assertTrue(vm.verify_result(self.root, self.manifest, self.result, 'ssh'))
        self.result['transport']['host_platform'] = 'Win32NT'
        with self.assertRaisesRegex(ValueError, 'transport binding'):
            vm.verify_result(self.root, self.manifest, self.result, 'ssh')

    def test_empty_success_output_is_rejected(self):
        self.result['tests'][0]['stdout'] = self.output_artifact('tests.stdout.log', b'')
        with self.assertRaisesRegex(ValueError, 'summary'):
            self.verify()

    def test_timeout_and_cleanup_failure_are_not_passes(self):
        self.result['tests'][0]['status'] = 'timed-out'
        self.assertFalse(self.verify())
        self.result['tests'][0]['status'] = 'passed'
        self.result['transport']['guest_cleanup'] = False
        self.assertFalse(self.verify())

    def test_traversal_is_rejected(self):
        self.result['tests'][0]['stdout']['file'] = '../outside.log'
        with self.assertRaisesRegex(ValueError, 'plain'):
            self.verify()

    def test_build_messages_only_select_test_executables(self):
        selected = {'reason': 'compiler-artifact', 'profile': {'test': True}, 'target': {'name': 'suite'}, 'executable': '/target/suite.exe'}
        non_test = dict(selected, profile={'test': False}, executable='/target/app.exe')
        rows = vm.test_artifacts(map(json.dumps, [non_test, selected, selected]))
        self.assertEqual([row['file'] for row in rows], ['suite.exe'])
        with self.assertRaises(ValueError):
            vm.test_artifacts([json.dumps(non_test)])

    def source_build_inputs(self, suffix=''):
        repo = self.root / ('source-repo' + suffix)
        (repo / 'scripts').mkdir(parents=True)
        (repo / 'Cargo.lock').write_bytes(b'frozen lockfile')
        (repo / 'rust-toolchain.toml').write_bytes(b'frozen toolchain')
        script_names = (
            'windows-vm-guest.ps1', 'run-windows-vm-tests.ps1',
            'windows-vm-acceptance.ps1', 'windows-vm-recovery-acceptance.ps1')
        for name in script_names:
            (repo / 'scripts' / name).write_bytes(('source ' + name).encode())
        (repo / 'scripts' / 'measure-windows-binary.ps1').write_bytes(b'identity measurer fixture')
        target_directory = repo / 'target'
        artifact = target_directory / vm.TARGET / 'debug' / 'deps' / 'suite.exe'
        application = target_directory / vm.TARGET / 'release' / 'DarkReNamer.exe'
        artifact.parent.mkdir(parents=True)
        application.parent.mkdir(parents=True)
        artifact.write_bytes(b'stale shared target test executable')
        application.write_bytes(b'stale shared target application executable')
        return repo, target_directory, artifact, application, script_names

    @classmethod
    def windows_build_receipt_tool(cls):
        if not hasattr(cls, '_windows_build_receipt_tool'):
            scratch = tempfile.TemporaryDirectory(prefix='darkrenamer-test-build-receipts-')
            cls.addClassCleanup(scratch.cleanup)
            binary = Path(scratch.name) / ('windows-build.exe' if os.name == 'nt' else 'windows-build')
            subprocess.run(['rustc', '--edition=2024', '-Dwarnings',
                            str(SCRIPT_ROOT / 'windows_build.rs'), '-o', str(binary)],
                           cwd=REPOSITORY_ROOT, check=True, timeout=120)
            cls._windows_build_receipt_tool = binary
        return cls._windows_build_receipt_tool

    def build_source_bundle(self, repo, target_directory, output, status_values=None,
                            source_values=None, outputs=None, target_directories=None,
                            target_permissions=None, reported_artifact_path=None,
                            reported_metadata_target=None, focused_profile=None,
                            focused_case=None, focused_kind='icon', refresh_profile=False,
                            virtual_execution=None, runtime_model=False, commands=None,
                            private_symbol_output=None,
                            missing_pdb=None, additional_test=False, tooling=None,
                            cargo_target_name=None):
        outputs = outputs if outputs is not None else {}
        target_directories = target_directories if target_directories is not None else []
        target_permissions = target_permissions if target_permissions is not None else []

        profile_by_selector = {
            'workspace': 'debug', 'focused-debug': 'debug', 'focused-release': 'release',
            'runtime-model': 'release', 'refresh-profile': 'release', 'virtual-execution': 'release',
        }
        build_tool = str(self.windows_build_receipt_tool())
        run_native = subprocess.run

        def run(command, **kwargs):
            self.assertEqual(command[0], build_tool)
            if command[1] in ('bundle-manifest', 'private-symbols'):
                return run_native(command, **kwargs)
            self.assertEqual(command[2], str(repo))
            if commands is not None:
                commands.append(command)
            target_root = Path(command[3])
            target_directories.append(target_root)
            target_permissions.append(stat.S_IMODE(target_root.stat().st_mode))
            if command[1] == 'test':
                profile = profile_by_selector[command[4]]
                artifact = target_root / vm.TARGET / profile / 'deps' / 'suite.exe'
                artifact.parent.mkdir(parents=True)
                artifact.write_bytes(b'test executable bytes')
                if private_symbol_output is not None and missing_pdb != 'test':
                    artifact.with_suffix('.pdb').write_bytes(b'test PDB bytes')
                outputs['test'] = artifact
                compiler_artifact = {
                    'reason': 'compiler-artifact', 'profile': {'test': True},
                    'target': {'name': (cargo_target_name if cargo_target_name is not None else
                                        'rename_windows_backend' if virtual_execution else
                                        'darknamer_app' if command[4] != 'workspace' else 'suite')},
                    'executable': str(reported_artifact_path or artifact),
                }
                kwargs['stdout'].write(json.dumps(compiler_artifact) + '\n')
                if additional_test:
                    second = artifact.with_name('other.exe')
                    second.write_bytes(b'other test executable bytes')
                    if private_symbol_output is not None:
                        second.with_suffix('.pdb').write_bytes(b'other test PDB bytes')
                    kwargs['stdout'].write(json.dumps(dict(
                        compiler_artifact, target={'name': 'other'}, executable=str(second))) + '\n')
            elif command[1] == 'application':
                application = target_root / vm.TARGET / 'release' / 'DarkReNamer.exe'
                application.parent.mkdir(parents=True, exist_ok=True)
                application.write_bytes(b'application executable bytes')
                if private_symbol_output is not None and missing_pdb != 'application':
                    application.with_suffix('.pdb').write_bytes(b'application PDB bytes')
                outputs['application'] = application
            else:
                self.fail('Unexpected Windows build tool command: ' + repr(command))
            return subprocess.CompletedProcess(command, 0)

        statuses = iter(status_values or ['', '', '', ''])
        revisions = iter(source_values or ['a' * 40] * 4)

        def build_source(binary, source_repo, phase, argument):
            self.assertEqual((str(binary), source_repo), (build_tool, repo))
            if phase == 'source':
                self.assertFalse(next(statuses))
                return next(revisions) + '\n' + profile_by_selector[argument] + '\n'
            revision = next(revisions)
            status = next(statuses) if revision == argument or phase == 'check-bundle' else None
            if revision != argument or status:
                raise RuntimeError({
                    'check-build': 'Checkout changed during the build',
                    'check-bundle': 'Checkout changed during source-built bundle creation',
                    'check-symbols': 'Checkout or measurement script changed during private symbol measurement',
                }[phase])

        def check_output(command, **kwargs):
            self.assertEqual(command[:3], [build_tool, 'metadata', str(repo)])
            target_directories.append(Path(command[3]))
            target = reported_metadata_target or command[3]
            return json.dumps({'target_directory': str(target)})

        @contextmanager
        def compile_tool(source_repo):
            self.assertEqual(source_repo, repo)
            yield Path(build_tool)

        with mock.patch.object(vm, 'windows_build_tool', side_effect=compile_tool), \
             mock.patch.object(vm, 'windows_build_source', side_effect=build_source), \
             mock.patch.object(vm.subprocess, 'run', side_effect=run), \
             mock.patch.object(vm.subprocess, 'check_output', side_effect=check_output):
            return vm.build_bundle(repo, output, tooling, focused_profile=focused_profile,
                                   focused_case=focused_case, focused_kind=focused_kind,
                                   refresh_profile=refresh_profile, virtual_execution=virtual_execution,
                                   runtime_model=runtime_model,
                                   private_symbol_output=private_symbol_output)

    def test_windows_build_rust_contracts(self):
        binary = self.root / ('windows-build-tests.exe' if os.name == 'nt' else 'windows-build-tests')
        subprocess.run(['rustc', '--edition=2024', '-Dwarnings', '--test',
                        str(SCRIPT_ROOT / 'windows_build.rs'), '-o', str(binary)],
                       cwd=REPOSITORY_ROOT, check=True, timeout=120)
        subprocess.run([str(binary)], check=True, timeout=30)

    def test_source_bundle_manifest_keeps_python_json_bytes_for_cargo_target_text(self):
        repo, target, _, _, _ = self.source_build_inputs('-receipt-text')
        bundle = self.root / 'receipt-text-bundle'
        # Control characters, DEL, BMP and supplementary characters, and a
        # lone surrogate all have distinct escaping rules in the manifest.
        name = 'suite " \\ \0\b\t\n\f\r\x1f\x7f 한글 🐈 \ud800'
        manifest = self.build_source_bundle(repo, target, bundle, cargo_target_name=name)
        self.assertEqual(manifest['test_binaries'][0]['name'], name)
        self.assertEqual((bundle / 'bundle.json').read_text(), json.dumps(manifest, indent=2))

    def test_native_build_receipts_reject_malformed_wire_without_output(self):
        binary = self.windows_build_receipt_tool()
        sha = 'a' * 40
        digest = 'b' * 64
        row = b'0074\tsuite.exe\t' + digest.encode('ascii')
        manifest_args = [str(binary), 'bundle-manifest', 'workspace', sha, digest, digest, digest]
        symbols_args = [str(binary), 'private-symbols', 'workspace', sha, *([digest] * 4)]
        for args, payload in (
                (manifest_args + ['extra'], row),
                (manifest_args, row + b'\n' + row),
                (manifest_args, b'zzzz' + row[4:]),
                (manifest_args, row + b'\textra'),
                (manifest_args[:2] + ['invalid-selector'] + manifest_args[3:], row),
                (symbols_args, row)):
            with self.subTest(args=args, payload=payload):
                process = subprocess.run(args, input=payload, capture_output=True, timeout=30)
                self.assertEqual(process.returncode, 1)
                self.assertEqual(process.stdout, b'')
                self.assertTrue(process.stderr)

    def test_windows_build_source_must_match_before_compilation(self):
        (self.root / 'scripts').mkdir()
        (self.root / 'scripts' / 'windows_build.rs').write_bytes(b'changed host build source')
        with mock.patch.object(vm.subprocess, 'run') as run:
            with self.assertRaisesRegex(ValueError, 'Windows build runner source digest mismatch'):
                with vm.windows_build_tool(self.root):
                    self.fail('Unverified Windows build source was compiled.')
            run.assert_not_called()

    def test_source_bundle_routes_refresh_profile_and_stages_verified_tooling(self):
        repo, target, _, _, _ = self.source_build_inputs('-refresh-profile')
        bundle = self.root / 'refresh-profile-bundle'
        commands = []
        tooling = object()
        with mock.patch.object(vm, 'stage_verified_tooling') as stage:
            manifest = self.build_source_bundle(repo, target, bundle, refresh_profile=True,
                                                tooling=tooling, commands=commands)
        stage.assert_called_once_with(tooling, bundle)
        self.assertEqual(commands[0][1], 'test')
        self.assertEqual(commands[0][4], 'refresh-profile')
        self.assertEqual(manifest['diagnostic']['test_profile'], 'release')
        self.assertEqual(manifest['diagnostic']['test_name'], vm.REFRESH_PROFILE_TEST)

    def test_runtime_model_cli_and_source_bundle_are_fixed_and_separate(self):
        args = vm.parse_arguments(['--ssh-host', 'prepared-vm', '--expected-vm-id',
                                   '11111111-2222-3333-4444-555555555555',
                                   '--profile-runtime-model'])
        self.assertEqual((args.test_timeout_seconds, args.desktop_scale,
                          args.desktop_width, args.desktop_height), (1200, 100, 1366, 768))
        args.acceptance_profile_sha256 = 'b' * 64
        self.assertIn('-ProfileRuntimeModel', vm.controller_task_arguments(self.root, args))
        self.assertFalse(vm.parse_arguments(['--ssh-host', 'prepared-vm']).profile_runtime_model)
        for extra in (['--profile-refresh-stages'], ['--focused-icon-tests'],
                      ['--virtual-execution-count', '100', '--virtual-execution-iteration', '1'],
                      ['--prepare-only'], ['--test-timeout-seconds', '1199']):
            with self.subTest(extra=extra), redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit):
                    vm.parse_arguments(['--ssh-host', 'prepared-vm', '--expected-vm-id',
                                        '11111111-2222-3333-4444-555555555555',
                                        '--profile-runtime-model', *extra])
        repo, target, _, _, _ = self.source_build_inputs('-runtime-model')
        commands = []
        manifest = self.build_source_bundle(repo, target, self.root / 'runtime-model-bundle',
                                            runtime_model=True, commands=commands)
        self.assertEqual(manifest['diagnostic'], {
            'kind': vm.RUNTIME_MODEL_KIND, 'test_profile': 'release',
            'test_name': vm.RUNTIME_MODEL_TEST, 'scope': vm.RUNTIME_MODEL_SCOPE,
            'schema_version': 1, 'records': 183})
        self.assertEqual([row['name'] for row in manifest['test_binaries']], ['darknamer_app'])
        self.assertEqual(commands[0][1], 'test')
        self.assertEqual(commands[0][4], 'runtime-model')
        private = self.root / 'runtime-model-symbols'
        def measure(_script, exe, pdb, output):
            record = {'schema_version': 1,
                      'executable': {'sha256': vm.sha256(exe)},
                      'debug_symbols': {'pdb_sha256': vm.sha256(pdb),
                                        'guid': '4f7eddc7-cf33-b9e9-4c4c-44205044422e',
                                        'age': 1}}
            output.write_text(json.dumps(record))
            return record
        with mock.patch.object(vm, 'measure_private_binary', side_effect=measure):
            self.build_source_bundle(repo, target, self.root / 'runtime-symbol-bundle',
                                     runtime_model=True, private_symbol_output=private)
        receipt = json.loads((private / 'private-symbols.json').read_text())
        self.assertEqual(receipt['test_profile'], 'release')
        self.assertEqual([row['role'] for row in receipt['binaries']],
                         ['application', 'test:suite.exe'])
        self.assertTrue((private / 'suite.pdb').is_file())

    @staticmethod
    def runtime_model_samples():
        samples = []
        for rows in (100, 1000, 10000):
            group = min(rows // 10, 1000)
            for repetition in (1, 2, 3):
                for distribution in ('unique', 'collision_pairs', 'large_collision_group'):
                    samples.append(dict(kind='runtime-model-baseline', schema_version=1,
                                        scope='instrumented-windows-libtest',
                                        icon_worker_attached=False, operation='preview_full',
                                        distribution=distribution, rows=rows, repetition=repetition,
                                        preview_cache_ns=12000, affected_rows=rows, changed_rows=rows,
                                        blocker_rows=0 if distribution == 'unique' else
                                        rows if distribution == 'collision_pairs' else group,
                                        functional_checks=rows, status='pass'))
                for distribution in ('unique_to_unique', 'enter_collision',
                                     'leave_collision', 'unchanged_windows_key',
                                     'large_group_leave'):
                    samples.append(dict(kind='runtime-model-baseline', schema_version=1,
                                        scope='instrumented-windows-libtest',
                                        icon_worker_attached=False, operation='preview_single_edit',
                                        distribution=distribution, rows=rows, repetition=repetition,
                                        model_edit_ns=1000, preview_cache_ns=2000,
                                        affected_rows=(2 if distribution in ('enter_collision',
                                                                              'leave_collision') else 1),
                                        changed_rows=(2 if distribution == 'leave_collision' else
                                                      group if distribution == 'large_group_leave' else 1),
                                        blocker_rows=(1 if distribution == 'enter_collision' else
                                                      group - 1 if distribution == 'large_group_leave' else 0),
                                        functional_checks=rows, status='pass'))
                for distribution in ('sorted', 'reverse', 'shuffled', 'equal_keys'):
                    samples.append(dict(kind='runtime-model-baseline', schema_version=1,
                                        scope='instrumented-windows-libtest',
                                        icon_worker_attached=False, operation='sort_model',
                                        distribution=distribution, rows=rows, repetition=repetition,
                                        sort_inclusive_ns=20000, compare_nested_ns=9000,
                                        comparisons=rows, selection='none',
                                        changed=distribution not in ('sorted', 'equal_keys'),
                                        functional_checks=rows, status='pass'))
                for distribution in ('sorted', 'reverse', 'shuffled', 'equal_keys'):
                    choices = ('none', 'sparse', 'broad') if rows == 10000 and distribution == 'shuffled' else ('none', 'sparse')
                    for selection in choices:
                        selected = 0 if selection == 'none' else 3 if selection == 'sparse' else rows // 2
                        samples.append(dict(kind='runtime-model-baseline', schema_version=1,
                                            scope='instrumented-windows-libtest',
                                            icon_worker_attached=False, operation='sort_command',
                                            distribution=distribution, rows=rows, repetition=repetition,
                                            selection=selection, selected_rows=selected, snapshot_ns=100,
                                            sort_inclusive_ns=20000, compare_nested_ns=9000,
                                            comparisons=rows, token_remap_ns=150,
                                            native_refresh_ns=1200 if distribution not in ('sorted', 'equal_keys') else 0,
                                            selection_restore_ns=500, post_controls_ns=250,
                                            changed=distribution not in ('sorted', 'equal_keys'),
                                            functional_checks=rows + selected + 5, status='pass'))
        return samples

    def test_runtime_model_inventory_rejects_corrupt_or_missing_measurements(self):
        samples = self.runtime_model_samples()
        self.assertEqual(len(samples), 183)
        self.assertEqual([sum(row['rows'] == count for row in samples)
                          for count in (100, 1000, 10000)], [60, 60, 63])
        def output(records):
            return '\n'.join(json.dumps(row, separators=(',', ':')) for row in records)
        self.assertEqual(len(vm.verify_runtime_model_records(output(samples))), 183)
        for mutation in ('missing', 'duplicate', 'extra', 'bool_time', 'negative_time',
                         'wrong_scope', 'bad_nested', 'wrong_selection', 'stale_group', 'missing_peer', 'failed_status'):
            changed = copy.deepcopy(samples)
            if mutation == 'missing': changed.pop()
            elif mutation == 'duplicate': changed[1] = copy.deepcopy(changed[0])
            elif mutation == 'extra': changed.append(copy.deepcopy(changed[-1]))
            elif mutation == 'bool_time': changed[0]['preview_cache_ns'] = True
            elif mutation == 'negative_time': changed[0]['preview_cache_ns'] = -1
            elif mutation == 'wrong_scope': changed[0]['scope'] = 'production-gui'
            elif mutation == 'bad_nested': changed[8]['compare_nested_ns'] = 30000
            elif mutation == 'stale_group':
                next(row for row in changed if row['distribution'] == 'large_group_leave')['affected_rows'] = 10
            elif mutation == 'missing_peer':
                next(row for row in changed if row['distribution'] == 'leave_collision')['affected_rows'] = 1
            elif mutation == 'wrong_selection': changed[-1]['selected_rows'] = 0
            else: changed[-1]['status'] = 'fail'
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                vm.verify_runtime_model_records(output(changed))
        with self.assertRaisesRegex(ValueError, 'malformed JSON'):
            vm.verify_runtime_model_records(output(samples) + '\n{"kind":"runtime-model-baseline"')

    def test_runtime_model_result_binds_real_bundle_shape_and_clean_job(self):
        binary = dict(self.test)
        runner = self.artifact('windows-vm-guest.ps1', b'guest runner')
        diagnostic = {'kind': vm.RUNTIME_MODEL_KIND, 'test_profile': 'release',
                      'test_name': vm.RUNTIME_MODEL_TEST, 'scope': vm.RUNTIME_MODEL_SCOPE,
                      'schema_version': 1, 'records': 183}
        manifest = dict(self.manifest, test_binaries=[binary], runner=runner,
                        diagnostic=diagnostic)
        records = self.runtime_model_samples()
        output = ('running 1 test\ntest ' + vm.RUNTIME_MODEL_TEST + ' ... ' +
                  json.dumps(records[0]) + '\n' +
                  '\n'.join(json.dumps(row) for row in records[1:]) +
                  '\nok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; '
                  '0 measured; 401 filtered out; finished in 0.2s\n')
        stdout = self.output_artifact('runtime-model.stdout.txt', output.encode())
        stderr = self.output_artifact('runtime-model.stderr.txt', b'')
        row = dict(binary, test_name=vm.RUNTIME_MODEL_TEST, status='passed',
                   job_cleanup=True, exit_code=0, failure_reason=None,
                   passed=1, failed=0, ignored=0, stdout=stdout, stderr=stderr,
                   process_lifecycle={'pid': 1234, 'start_time_utc_ticks': '638975000000000000'})
        job = {'pid': 1234, 'process_start_time_utc_ticks': '638975000000000000',
               'status': 'clean', 'job_empty': True, 'job_closed': True,
               'capture_complete': True, 'had_survivors': False,
               'forced_termination': False, 'active_processes_at_close': 0}
        result = dict(manifest, status='passed', gui=None, tests=[row],
                      process_job_cleanup=[job], transport={
                          'task_kind': 'core', 'status': 'collected',
                          'guest_cleanup': True, 'raw_cleanup': {}})
        with mock.patch.object(vm, 'verify_controller_cleanup'), \
             mock.patch.object(vm, 'verify_current_anchor_from_bundle'), \
             mock.patch.object(vm, '_verify_v2_result_owned_binding'), \
             mock.patch.object(vm, 'verify_transport_binding'):
            observed = vm.verify_runtime_model_result(
                self.root, manifest, result, 'ssh', 'a-vm-id', 'b' * 64)
            self.assertEqual((observed['records'], observed['filtered_out']), (183, 401))
            self.assertEqual(observed['stdout_sha256'], stdout['sha256'])
            for mutation in ('wrong_source', 'wrong_job', 'truncated_transcript',
                             'missing_test_name'):
                changed = copy.deepcopy(result)
                if mutation == 'wrong_source': changed['source_sha'] = 'b' * 40
                elif mutation == 'wrong_job': changed['process_job_cleanup'][0]['job_closed'] = False
                elif mutation == 'truncated_transcript': changed['tests'][0]['stdout']['bytes'] -= 1
                else: changed['tests'][0]['test_name'] = 'another-test'
                with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                    vm.verify_runtime_model_result(
                        self.root, manifest, changed, 'ssh', 'a-vm-id', 'b' * 64)

    def test_virtual_execution_bundle_builds_one_release_backend_binary(self):
        repo, target, _, _, _ = self.source_build_inputs('-virtual-execution')
        commands = []
        manifest = self.build_source_bundle(
            repo, target, self.root / 'virtual-execution-bundle',
            virtual_execution=(1000, 2), commands=commands)
        self.assertEqual(manifest['diagnostic'], {
            'kind': 'virtual-execution', 'test_profile': 'release',
            'test_name': vm.VIRTUAL_EXECUTION_TEST, 'count': 1000,
            'iteration': 2, 'media': 'virtual', 'evidence_class': 'virtual-execution',
            'scope': 'vm-durable', 'variant': 'baseline', 'topology': 'same-parent'})
        self.assertEqual([row['name'] for row in manifest['test_binaries']],
                         ['rename_windows_backend'])
        self.assertEqual(commands[0][1], 'test')
        self.assertEqual(commands[0][4], 'virtual-execution')

    def test_virtual_execution_private_symbols_record_the_release_profile(self):
        repo, target, _, _, _ = self.source_build_inputs('-virtual-symbols')
        bundle = self.root / 'virtual-symbol-bundle'
        private = self.root / 'virtual-private-symbols'

        def measure(_script, exe, pdb, output):
            record = {'schema_version': 1, 'executable': {'sha256': vm.sha256(exe)},
                      'debug_symbols': {'pdb_sha256': vm.sha256(pdb),
                                        'guid': '4f7eddc7-cf33-b9e9-4c4c-44205044422e', 'age': 1}}
            output.write_text(json.dumps(record))
            return record

        with mock.patch.object(vm, 'measure_private_binary', side_effect=measure):
            manifest = self.build_source_bundle(repo, target, bundle, virtual_execution=(100, 0),
                                                private_symbol_output=private)
        receipt = json.loads((private / 'private-symbols.json').read_text())
        self.assertEqual(manifest['diagnostic']['test_profile'], 'release')
        self.assertEqual(receipt['test_profile'], 'release')
        self.assertEqual(receipt['bundle_manifest_sha256'], vm.sha256(bundle / 'bundle.json'))

    def test_private_symbols_are_external_and_bound_to_source_bundle(self):
        repo, target, _, _, _ = self.source_build_inputs('-private-symbols')
        bundle = self.root / 'private-bundle'
        private = self.root / 'private-symbols'

        def measure(_script, exe, pdb, output):
            record = {'schema_version': 1,
                      'executable': {'sha256': vm.sha256(exe)},
                      'debug_symbols': {'pdb_sha256': vm.sha256(pdb),
                                        'guid': '4f7eddc7-cf33-b9e9-4c4c-44205044422e',
                                        'age': 1}}
            output.write_text(json.dumps(record))
            return record

        with mock.patch.object(vm, 'measure_private_binary', side_effect=measure):
            manifest = self.build_source_bundle(
                repo, target, bundle, focused_profile='release',
                private_symbol_output=private)
        receipt = json.loads((private / 'private-symbols.json').read_text())
        self.assertEqual(receipt['source_sha'], manifest['source_sha'])
        self.assertEqual(receipt['bundle_manifest_sha256'], vm.sha256(bundle / 'bundle.json'))
        self.assertEqual(receipt['test_profile'], 'release')
        self.assertEqual(receipt['rust_toolchain_sha256'], vm.sha256(repo / 'rust-toolchain.toml'))
        self.assertEqual([row['role'] for row in receipt['binaries']],
                         ['application', 'test:suite.exe'])
        self.assertEqual({path.name for path in private.iterdir()},
                         {'DarkReNamer.exe', 'DarkReNamer.pdb', 'DarkReNamer.exe.measurement.json',
                          'suite.exe', 'suite.pdb', 'suite.exe.measurement.json',
                          'private-symbols.json'})
        self.assertEqual(set(manifest['application']), {'file', 'sha256'})
        self.assertEqual(set(manifest['test_binaries'][0]), {'name', 'file', 'sha256'})
        self.assertFalse(any(path.suffix == '.pdb' for path in bundle.iterdir()))
        self.assertEqual(vm.parse_arguments([
            '--prepare-only', '--output', str(self.root / 'next-bundle'),
            '--private-symbol-output', str(self.root / 'next-symbols')
        ]).private_symbol_output, self.root / 'next-symbols')

    def test_private_symbols_include_every_ordinary_test_pair_with_private_mode(self):
        repo, target, _, _, _ = self.source_build_inputs('-private-ordinary')
        bundle = self.root / 'ordinary-bundle'
        private = self.root / 'ordinary-symbols'

        def measure(_script, exe, pdb, output):
            record = {'schema_version': 1,
                      'executable': {'sha256': vm.sha256(exe)},
                      'debug_symbols': {'pdb_sha256': vm.sha256(pdb),
                                        'guid': '4f7eddc7-cf33-b9e9-4c4c-44205044422e',
                                        'age': 1}}
            output.write_text(json.dumps(record))
            return record

        original_umask = os.umask(0o022)
        try:
            with mock.patch.object(vm, 'measure_private_binary', side_effect=measure):
                manifest = self.build_source_bundle(
                    repo, target, bundle, private_symbol_output=private,
                    additional_test=True)
        finally:
            os.umask(original_umask)
        receipt = json.loads((private / 'private-symbols.json').read_text())
        self.assertEqual([row['role'] for row in receipt['binaries']],
                         ['application', 'test:other.exe', 'test:suite.exe'])
        self.assertEqual([row['file'] for row in manifest['test_binaries']],
                         ['other.exe', 'suite.exe'])
        self.assertEqual({row['executable_sha256'] for row in receipt['binaries'][1:]},
                         {row['sha256'] for row in manifest['test_binaries']})
        self.assertEqual(stat.S_IMODE(private.stat().st_mode), 0o700)
        if os.name == 'posix':
            self.assertEqual(private.stat().st_uid, os.geteuid())
        self.assertTrue((private / 'other.pdb').is_file())
        self.assertTrue((private / 'suite.pdb').is_file())
        self.assertFalse(any(path.suffix == '.pdb' for path in bundle.iterdir()))

    def test_private_symbols_require_fresh_matching_inputs(self):
        repo, target, _, _, _ = self.source_build_inputs('-private-failures')
        bundle = self.root / 'failure-bundle'
        private = self.root / 'failure-private'
        with self.assertRaisesRegex(RuntimeError, 'application PDB is missing'):
            self.build_source_bundle(repo, target, bundle, private_symbol_output=private,
                                     missing_pdb='application')
        self.assertFalse(private.exists())
        with self.assertRaisesRegex(RuntimeError, 'test:suite.exe PDB is missing'):
            self.build_source_bundle(repo, target, self.root / 'missing-test-bundle',
                                     private_symbol_output=private, missing_pdb='test')
        self.assertFalse(private.exists())
        for path in (repo / 'inside', bundle / 'inside', bundle.parent):
            with self.subTest(path=path), self.assertRaises(ValueError):
                vm.resolve_private_symbol_output(repo, bundle, path)
        with self.assertRaisesRegex(ValueError, 'absolute'):
            vm.resolve_private_symbol_output(repo, bundle, Path('relative-symbols'))
        private.mkdir()
        with self.assertRaisesRegex(ValueError, 'new directory'):
            vm.resolve_private_symbol_output(repo, bundle, private)

        other = self.root / 'mismatch-private'
        with mock.patch.object(vm, 'measure_private_binary', side_effect=RuntimeError('PDB GUID and age do not match')):
            with self.assertRaisesRegex(RuntimeError, 'PDB GUID and age do not match'):
                self.build_source_bundle(repo, target, self.root / 'mismatch-bundle',
                                         private_symbol_output=other)
        self.assertFalse((other / 'private-symbols.json').exists())

    def test_private_symbols_reject_measurement_script_or_source_drift(self):
        for kind in ('script', 'source'):
            with self.subTest(kind=kind):
                repo, target, _, _, _ = self.source_build_inputs('-drift-' + kind)
                private = self.root / ('drift-symbols-' + kind)

                def measure(script, exe, pdb, output):
                    if kind == 'script':
                        script.write_bytes(b'changed measurement script')
                    record = {'schema_version': 1,
                              'executable': {'sha256': vm.sha256(exe)},
                              'debug_symbols': {'pdb_sha256': vm.sha256(pdb),
                                                'guid': '4f7eddc7-cf33-b9e9-4c4c-44205044422e',
                                                'age': 1}}
                    output.write_text(json.dumps(record))
                    return record

                status_values = ['', '', '', ' M scripts/measure-windows-binary.ps1'] if kind == 'source' else None
                with mock.patch.object(vm, 'measure_private_binary', side_effect=measure):
                    with self.assertRaisesRegex(RuntimeError, 'changed during private symbol measurement'):
                        self.build_source_bundle(
                            repo, target, self.root / ('drift-bundle-' + kind),
                            private_symbol_output=private, status_values=status_values)
                self.assertFalse((private / 'private-symbols.json').exists())
                self.assertTrue((private / 'DarkReNamer.exe.measurement.json').is_file())

    def test_focused_icon_bundle_builds_only_selected_app_library_profile(self):
        for profile in ('debug', 'release'):
            with self.subTest(profile=profile):
                repo, target, _, _, _ = self.source_build_inputs('-focused-' + profile)
                commands = []
                manifest = self.build_source_bundle(
                    repo, target, self.root / ('focused-' + profile),
                    focused_profile=profile, commands=commands)
                self.assertEqual(manifest['diagnostic'], {
                    'kind': 'focused-icon-tests', 'test_profile': profile,
                    'test_filter': vm.FOCUSED_ICON_FILTER,
                    'test_names': [vm.FOCUSED_ICON_FILTER + case
                                   for case in vm.FOCUSED_ICON_CASES]})
                self.assertEqual([row['name'] for row in manifest['test_binaries']],
                                 ['darknamer_app'])
                self.assertEqual(commands[0][1], 'test')
                self.assertEqual(commands[0][4], 'focused-' + profile)
                selected = self.build_source_bundle(
                    repo, target, self.root / ('selected-' + profile),
                    focused_profile=profile, focused_case=vm.FOCUSED_ICON_CASES[2])
                self.assertEqual(selected['diagnostic']['test_name'],
                                 vm.FOCUSED_ICON_FILTER + vm.FOCUSED_ICON_CASES[2])

    def test_focused_refresh_bundle_builds_exact_app_library_inventory(self):
        for profile in ('debug', 'release'):
            with self.subTest(profile=profile):
                repo, target, _, _, _ = self.source_build_inputs('-native-refresh-' + profile)
                commands = []
                manifest = self.build_source_bundle(
                    repo, target, self.root / ('native-refresh-' + profile),
                    focused_profile=profile, focused_kind='refresh', commands=commands)
                self.assertEqual(manifest['diagnostic'], {
                    'kind': 'focused-refresh-tests', 'test_profile': profile,
                    'test_filter': vm.FOCUSED_REFRESH_FILTER,
                    'test_names': [vm.FOCUSED_REFRESH_FILTER + case
                                   for case in vm.FOCUSED_REFRESH_CASES]})
                self.assertEqual([row['name'] for row in manifest['test_binaries']],
                                 ['darknamer_app'])
                self.assertEqual(commands[0][1], 'test')
                self.assertEqual(commands[0][4], 'focused-' + profile)
                selected = self.build_source_bundle(
                    repo, target, self.root / ('native-refresh-single-' + profile),
                    focused_profile=profile, focused_kind='refresh',
                    focused_case=vm.FOCUSED_REFRESH_CASES[2])
                self.assertEqual(selected['diagnostic']['test_name'],
                                 vm.FOCUSED_REFRESH_FILTER + vm.FOCUSED_REFRESH_CASES[2])

    def test_source_bundle_manifest_uses_frozen_input_digests(self):
        repo, target, artifact, application, script_names = self.source_build_inputs()
        output = self.root / 'source-bundle'
        outputs = {}
        target_directories = []
        target_permissions = []
        with mock.patch.dict(os.environ, {'CARGO_TARGET_DIR': str(target)}):
            manifest = self.build_source_bundle(
                repo, target, output, outputs=outputs,
                target_directories=target_directories,
                target_permissions=target_permissions)
        self.assertEqual(manifest['source_sha'], 'a' * 40)
        self.assertEqual(manifest['cargo_lock_sha256'], hashlib.sha256(b'frozen lockfile').hexdigest())
        self.assertEqual(manifest['application']['sha256'], hashlib.sha256(b'application executable bytes').hexdigest())
        self.assertEqual(manifest['test_binaries'][0]['sha256'], hashlib.sha256(b'test executable bytes').hexdigest())
        self.assertTrue(target_directories)
        self.assertEqual(len(set(target_directories)), 1)
        self.assertNotEqual(target_directories[0], target.resolve())
        self.assertEqual(target_permissions, [0o700, 0o700])
        self.assertFalse(target_directories[0].exists(), 'private build tree must be removed after staging')
        for key in ('test', 'application'):
            relative = outputs[key].resolve(strict=False).relative_to(target_directories[0])
            self.assertTrue(relative.parts)
        self.assertEqual(artifact.read_bytes(), b'stale shared target test executable')
        self.assertEqual(application.read_bytes(), b'stale shared target application executable')
        self.assertEqual((output / 'suite.exe').read_bytes(), b'test executable bytes')
        self.assertEqual((output / 'DarkReNamer.exe').read_bytes(), b'application executable bytes')
        for name in script_names:
            self.assertEqual((output / name).read_bytes(), (repo / 'scripts' / name).read_bytes())

    def test_source_bundle_rejects_shared_target_and_metadata_redirects(self):
        repo, target, artifact, _, _ = self.source_build_inputs('-redirect')
        for kind in ('artifact', 'metadata'):
            output = self.root / ('source-bundle-redirect-' + kind)
            kwargs = ({'reported_artifact_path': artifact} if kind == 'artifact' else
                      {'reported_metadata_target': target})
            with self.subTest(kind=kind), self.assertRaisesRegex(
                    RuntimeError, 'outside the fresh Cargo target|metadata target directory'):
                self.build_source_bundle(repo, target, output, **kwargs)
            self.assertFalse((output / 'bundle.json').exists())

    def test_source_bundle_rejects_input_mutation_after_clean_check(self):
        inputs = ('test', 'application', 'script', 'Cargo.lock')
        for kind in inputs:
            with self.subTest(kind=kind):
                repo, target, artifact, application, _ = self.source_build_inputs('-' + kind)
                output = self.root / ('source-bundle-mutated-' + kind)
                outputs = {}
                source = repo / 'scripts' / 'windows-vm-guest.ps1' if kind == 'script' else (
                    repo / 'Cargo.lock' if kind == 'Cargo.lock' else None)
                real_copyfile = vm.shutil.copyfile
                changed = False

                if kind == 'Cargo.lock':
                    real_verify = vm.verify_frozen_files

                    def mutate_then_verify(sources, frozen, label):
                        nonlocal changed
                        if not changed:
                            source.write_bytes(b'mutated after source digest freeze')
                            changed = True
                        return real_verify(sources, frozen, label)

                    with mock.patch.object(vm, 'verify_frozen_files', side_effect=mutate_then_verify):
                        with self.assertRaisesRegex(RuntimeError, 'changed during bundle creation'):
                            self.build_source_bundle(repo, target, output)
                    self.assertFalse((output / 'bundle.json').exists())
                    continue

                def mutate_then_copy(copy_source, destination):
                    nonlocal changed
                    expected = ({'test': outputs.get('test'),
                                 'application': outputs.get('application'),
                                 'script': source, 'Cargo.lock': source}[kind])
                    if not changed and Path(copy_source) == expected:
                        Path(copy_source).write_bytes(b'mutated after source digest freeze')
                        changed = True
                    return real_copyfile(copy_source, destination)

                with mock.patch.object(vm.shutil, 'copyfile', side_effect=mutate_then_copy):
                    with self.assertRaisesRegex(RuntimeError, 'frozen digest'):
                        self.build_source_bundle(repo, target, output, outputs=outputs)
                self.assertFalse((output / 'bundle.json').exists())

    def test_source_bundle_rejects_destination_mutation_during_copy(self):
        repo, target, _, _, _ = self.source_build_inputs('-destination')
        output = self.root / 'source-bundle-mutated-destination'
        real_copyfile = vm.shutil.copyfile

        def copy_and_corrupt(source, destination):
            real_copyfile(source, destination)
            if Path(destination) == output / 'DarkReNamer.exe':
                Path(destination).write_bytes(b'corrupt bundle destination')
            return Path(destination)

        with mock.patch.object(vm.shutil, 'copyfile', side_effect=copy_and_corrupt):
            with self.assertRaisesRegex(RuntimeError, 'frozen digest'):
                self.build_source_bundle(repo, target, output)
        self.assertFalse((output / 'bundle.json').exists())

    def test_source_bundle_rechecks_clean_checkout_after_all_copies(self):
        repo, target, _, _, _ = self.source_build_inputs('-dirty')
        output = self.root / 'source-bundle-dirty-after-copy'
        with self.assertRaisesRegex(RuntimeError, 'Checkout changed during source-built bundle creation'):
            self.build_source_bundle(repo, target, output, status_values=['', '', ' M scripts/windows-vm-guest.ps1'])
        self.assertFalse((output / 'bundle.json').exists())

    def test_source_bundle_rechecks_head_after_all_copies(self):
        repo, target, _, _, _ = self.source_build_inputs('-changed-head')
        output = self.root / 'source-bundle-changed-head'
        with self.assertRaisesRegex(RuntimeError, 'Checkout changed during source-built bundle creation'):
            self.build_source_bundle(repo, target, output, source_values=['a' * 40, 'a' * 40, 'b' * 40])
        self.assertFalse((output / 'bundle.json').exists())

    def test_transport_selection_is_mutually_exclusive(self):
        self.assertEqual(vm.parse_arguments(['--vm-name', 'vm']).vm_name, 'vm')
        self.assertEqual(vm.parse_arguments(['--ssh-host', 'darkrenamer-vm']).ssh_host, 'darkrenamer-vm')
        for arguments in ([], ['--vm-name', 'vm', '--ssh-host', 'alias']):
            self.assert_arguments_rejected(arguments)

    def test_prepare_only_is_transport_free_and_requires_new_explicit_output(self):
        args = vm.parse_arguments(['--prepare-only', '--output', '/external/new-bundle'])
        self.assertTrue(args.prepare_only)
        self.assertIsNone(args.ssh_host)
        self.assertIsNone(args.vm_name)
        for arguments in (
                ['--prepare-only'],
                ['--prepare-only', '--output', '/external/new-bundle', '--ssh-host', 'vm'],
                ['--prepare-only', '--output', '/external/new-bundle', '--desktop-scale', '100'],
                ['--prepare-only', '--output', '/external/new-bundle',
                 '--desktop-width', '800', '--desktop-height', '600']):
            self.assert_arguments_rejected(arguments)

    def test_candidate_options_are_atomic_and_require_vm_identity_for_execution(self):
        common = [
            '--candidate-handoff-root', '/handoff', '--candidate-source-root', '/source',
            '--candidate-run-metadata', '/run.json',
            '--candidate-artifact-metadata', '/artifact.json',
            '--candidate-source-sha', 'a' * 40, '--candidate-workflow-run', '10',
            '--candidate-run-attempt', '1', '--candidate-artifact-id', '20',
            '--candidate-executable-sha256', 'b' * 64,
        ]
        prepared = vm.parse_arguments(['--prepare-only', '--output', '/external/new', *common])
        self.assertTrue(prepared.candidate_mode)
        self.assert_arguments_rejected([
            '--prepare-only', '--output', '/external/new',
            '--private-symbol-output', '/external/symbols', *common])
        self.assert_arguments_rejected(['--prepare-only', '--output', '/external/new', *common[:-2]])
        self.assert_arguments_rejected(['--ssh-host', 'vm', *common])
        identity = '12345678-1234-5678-9abc-1234567890ab'
        running = vm.parse_arguments(['--ssh-host', 'vm', '--expected-vm-id', identity, *common])
        running.acceptance_profile_sha256 = 'b' * 64
        self.assertTrue(running.candidate_mode)
        self.assertEqual(running.expected_vm_id, identity)
        bundle = self.root / 'candidate-plan'
        bundle.mkdir()
        (bundle / 'bundle.json').write_text('{"schema_version":2}')
        command = vm.controller_invocation(bundle, running, pwsh='/usr/bin/pwsh')
        self.assertIn('-ExpectedGuestVmId', command)
        self.assertIn('-ExpectedBundleManifestSha256', command)
        self.assertIn(hashlib.sha256((bundle / 'bundle.json').read_bytes()).hexdigest(), command)
        direct = vm.parse_arguments(['--vm-name', 'vm', '--expected-vm-id', identity, *common])
        direct.acceptance_profile_sha256 = 'b' * 64
        with mock.patch.object(vm, 'winpath', side_effect=lambda path: 'C:\\evidence\\' + Path(path).name):
            direct_command = vm.controller_invocation(
                bundle, direct, {'helper': 'C:\\helper.ps1'})
        self.assertIn('-ExpectedGuestVmId', direct_command[-1])
        self.assertIn('-ExpectedBundleManifestSha256', direct_command[-1])

    def test_observer_cli_flags_are_role_scoped_and_forwarded(self):
        identity = '12345678-1234-5678-9abc-1234567890ab'
        ui = vm.parse_arguments([
            '--ssh-host', 'vm', '--expected-vm-id', identity,
            '--task-kind', 'ui', '--acceptance-manifest', '/inputs/ui.json',
            '--acceptance-mode', 'current-dpi', '--acceptance-appearance', 'system',
            '--acceptance-high-contrast',
        ])
        ui.acceptance_profile_sha256 = 'b' * 64
        ui_command = vm.controller_invocation(self.root, ui, pwsh='/usr/bin/pwsh')
        for value in (
                '-TaskKind', 'ui', '-AcceptanceOutputRoot', '-AcceptanceManifest',
                '-AcceptanceMode', 'current-dpi', '-AcceptanceHighContrast',
                '-ExpectedGuestVmId'):
            self.assertIn(value, ui_command)
        recovery_observer = self.root / 'windows-vm-recovery-acceptance.ps1'
        recovery_observer.write_bytes(b'recovery observer')
        recovery = vm.parse_arguments([
            '--ssh-host', 'vm', '--expected-vm-id', identity,
            '--task-kind', 'recovery', '--recovery-mode', 'ProcessCrash',
            '--recovery-export', '--recovery-intent-only-candidate-discard',
        ])
        recovery.acceptance_profile_sha256 = 'b' * 64
        recovery_command = vm.controller_invocation(
            self.root, recovery, pwsh='/usr/bin/pwsh')
        for value in (
                '-TaskKind', 'recovery', '-RecoveryOutputRoot', '-RecoveryMode',
                'ProcessCrash', '-RecoveryObserverSha256', '-RecoveryExport',
                '-RecoveryIntentOnlyCandidateDiscard', '-ExpectedGuestVmId'):
            self.assertIn(value, recovery_command)
        for arguments in (
                ['--ssh-host', 'vm', '--task-kind', 'ui'],
                ['--ssh-host', 'vm', '--expected-vm-id', identity,
                 '--task-kind', 'ui', '--acceptance-manifest', '/inputs/ui.json',
                 '--acceptance-mode', 'standard', '--acceptance-appearance', 'light',
                 '--acceptance-high-contrast'],
                ['--ssh-host', 'vm', '--expected-vm-id', identity,
                 '--task-kind', 'recovery', '--recovery-mode', 'WorkerClose',
                 '--recovery-export'],
                ['--ssh-host', 'vm', '--expected-vm-id', identity,
                 '--acceptance-mode', 'standard'],
                ['--ssh-host', 'vm', '--acceptance-text-scale-percent', '100'],
                ['--ssh-host', 'vm', '--recovery-fixture-count', '4096'],
                ['--ssh-host', 'vm', '--expected-vm-id', identity,
                 '--task-kind', 'recovery', '--recovery-mode', 'ProcessCrash',
                 '--test-timeout-seconds', '601'],
        ):
            self.assert_arguments_rejected(arguments)

    def test_candidate_bundle_uses_validated_handoff_without_building(self):
        repo, product_source, _, _, _, args = self.candidate_build_inputs()
        output = self.root / 'candidate-bundle'
        identities = [(repo, 'b' * 40), (product_source, 'a' * 40),
                      (repo, 'b' * 40), (product_source, 'a' * 40)]
        with mock.patch.object(vm, 'clean_source_identity', side_effect=identities), \
             mock.patch.object(vm, 'run_candidate_validators',
                               return_value='DarkReNamer-dry-run-10-1-windows') as validators, \
             mock.patch.object(vm.subprocess, 'run', side_effect=AssertionError('unexpected build')):
            manifest = vm.build_candidate_bundle(repo, output, args)
        validators.assert_called_once()
        validator_root, staged_source, staged_handoff, staged_run, staged_artifact, _ = \
            validators.call_args.args
        self.assertEqual(staged_source, product_source)
        self.assertEqual(validator_root.name, 'scripts')
        self.assertEqual(staged_handoff.name, 'handoff')
        self.assertEqual(staged_run.name, 'candidate-run.json')
        self.assertEqual(staged_artifact.name, 'candidate-artifact.json')
        self.assertNotEqual(staged_handoff, args.candidate_handoff_root)
        self.assertNotEqual(staged_run, args.candidate_run_metadata)
        self.assertNotEqual(staged_artifact, args.candidate_artifact_metadata)
        self.assertEqual(manifest['lane'], 'candidate-gui-only')
        self.assertEqual(manifest['test_binaries'], [])
        self.assertEqual(
            manifest['product']['candidate']['origin_authentication'], 'pending-hosted')
        self.assertEqual((output / 'DarkReNamer.exe').read_bytes(), b'exact candidate bytes')
        for role, leaf in (
                ('ui', 'windows-vm-acceptance.ps1'),
                ('recovery', 'windows-vm-recovery-acceptance.ps1')):
            self.assertEqual(manifest['harness']['observers'][role]['file'], leaf)
            self.assertEqual(
                manifest['harness']['observers'][role]['sha256'],
                hashlib.sha256((output / leaf).read_bytes()).hexdigest())

    def test_candidate_prepare_rejects_duplicate_run_and_artifact_metadata_keys(self):
        for metadata_kind in ('run', 'artifact'):
            with self.subTest(metadata_kind=metadata_kind):
                (repo, product_source, _, run_metadata,
                 artifact_metadata, args) = self.candidate_build_inputs('-' + metadata_kind)
                path = run_metadata if metadata_kind == 'run' else artifact_metadata
                text = path.read_text()
                path.write_text(text.replace('{', '{"id":999,', 1))
                with mock.patch.object(
                        vm, 'clean_source_identity',
                        side_effect=[(repo, 'b' * 40), (product_source, 'a' * 40)]), \
                     mock.patch.object(vm, 'run_candidate_validators') as validators:
                    with self.assertRaisesRegex(ValueError, 'duplicate field'):
                        vm.build_candidate_bundle(
                            repo, self.root / ('bundle-' + metadata_kind), args)
                validators.assert_not_called()

    def test_candidate_prepare_rejects_boolean_numeric_provenance_fields(self):
        mutations = (
            ('handoff', 'schema_version', True),
            ('handoff', 'schema_version', 1),
            ('handoff', 'package_layout', 'legacy'),
            ('run', 'id', True),
            ('artifact', 'expired', 0),
        )
        for index, (metadata_kind, field, value) in enumerate(mutations):
            with self.subTest(metadata_kind=metadata_kind, field=field):
                (repo, product_source, handoff, run_metadata,
                 artifact_metadata, args) = self.candidate_build_inputs(
                     f'-{index}-{metadata_kind}-{field}')
                path = {
                    'handoff': handoff / 'release-handoff.json',
                    'run': run_metadata,
                    'artifact': artifact_metadata,
                }[metadata_kind]
                metadata = json.loads(path.read_text())
                metadata[field] = value
                path.write_text(json.dumps(metadata))
                with mock.patch.object(
                        vm, 'clean_source_identity',
                        side_effect=[(repo, 'b' * 40), (product_source, 'a' * 40)]), \
                     mock.patch.object(vm, 'run_candidate_validators') as validators:
                    with self.assertRaisesRegex(ValueError, 'type|integer|identity'):
                        vm.build_candidate_bundle(
                            repo, self.root / ('typed-bundle-' + metadata_kind), args)
                validators.assert_not_called()

    def test_candidate_prepare_detects_source_mutation_during_staging_copy(self):
        (repo, product_source, _, run_metadata,
         _, args) = self.candidate_build_inputs()
        output = self.root / 'mutated-source-bundle'
        identities = [(repo, 'b' * 40), (product_source, 'a' * 40)]
        real_copyfile = vm.shutil.copyfile
        mutated = False

        def copy_and_mutate(source, destination):
            nonlocal mutated
            result = real_copyfile(source, destination)
            if not mutated and Path(source) == run_metadata:
                run_metadata.write_text('{"mutated":true}')
                mutated = True
            return result

        with mock.patch.object(vm, 'clean_source_identity', side_effect=identities), \
             mock.patch.object(vm, 'run_candidate_validators',
                               return_value='DarkReNamer-dry-run-10-1-windows'), \
             mock.patch.object(vm.shutil, 'copyfile', side_effect=copy_and_mutate):
            with self.assertRaisesRegex(RuntimeError, 'Candidate inputs changed'):
                vm.build_candidate_bundle(repo, output, args)

    def test_candidate_prepare_detects_destination_mutation_during_copy(self):
        repo, product_source, _, _, _, args = self.candidate_build_inputs()
        output = self.root / 'mutated-destination-bundle'
        identities = [(repo, 'b' * 40), (product_source, 'a' * 40)]
        real_copyfile = vm.shutil.copyfile

        def copy_and_corrupt(source, destination):
            result = real_copyfile(source, destination)
            if (Path(destination).parent == output and
                    Path(destination).name == 'candidate-artifact.json'):
                Path(destination).write_bytes(b'corrupt')
            return result

        with mock.patch.object(vm, 'clean_source_identity', side_effect=identities), \
             mock.patch.object(vm, 'run_candidate_validators') as validators, \
             mock.patch.object(vm.shutil, 'copyfile', side_effect=copy_and_corrupt):
            with self.assertRaisesRegex(RuntimeError, 'frozen digest'):
                vm.build_candidate_bundle(repo, output, args)
        validators.assert_called_once()

    def test_prepare_only_output_is_new_absolute_external_and_has_plain_ancestry(self):
        with tempfile.TemporaryDirectory() as external_directory:
            external = Path(external_directory)
            repo = external / 'repo'
            repo.mkdir()
            expected = external / 'new-bundle'
            self.assertEqual(vm.resolve_prepare_output_root(repo, expected), expected)
            with self.assertRaisesRegex(ValueError, 'absolute'):
                vm.resolve_prepare_output_root(repo, Path('relative'))
            with self.assertRaisesRegex(ValueError, 'outside'):
                vm.resolve_prepare_output_root(repo, repo / 'generated')
            occupied = external / 'occupied'
            occupied.mkdir()
            with self.assertRaisesRegex(ValueError, 'new directory'):
                vm.resolve_prepare_output_root(repo, occupied)
            linked_parent = external / 'linked-parent'
            (external / 'actual-parent').mkdir()
            linked_parent.symlink_to(external / 'actual-parent', target_is_directory=True)
            with self.assertRaisesRegex(ValueError, 'symlink'):
                vm.resolve_prepare_output_root(repo, linked_parent / 'generated')

    def test_desktop_geometry_requires_a_bounded_pair(self):
        args = vm.parse_arguments([
            '--ssh-host', 'vm', '--desktop-width', '800', '--desktop-height', '600'])
        self.assertEqual((args.desktop_width, args.desktop_height), (800, 600))
        for arguments in (
                ['--ssh-host', 'vm', '--desktop-width', '800'],
                ['--ssh-host', 'vm', '--desktop-height', '600'],
                ['--ssh-host', 'vm', '--desktop-width', '799', '--desktop-height', '600'],
                ['--ssh-host', 'vm', '--desktop-width', '800', '--desktop-height', '599'],
                ['--ssh-host', 'vm', '--desktop-width', '8193', '--desktop-height', '600'],
                ['--ssh-host', 'vm', '--desktop-width', '800', '--desktop-height', '4321'],
                ['--ssh-host', 'vm', '--desktop-mode', 'existing',
                 '--desktop-width', '800', '--desktop-height', '600']):
            self.assert_arguments_rejected(arguments)

    def test_vm_identity_is_validated_and_passed_to_both_controller_transports(self):
        identity = '12345678-1234-5678-9abc-1234567890ab'
        args = vm.parse_arguments(['--vm-name', 'VM', '--expected-vm-id', identity.upper()])
        args.acceptance_profile_sha256 = 'b' * 64
        self.assertEqual(args.expected_vm_id, identity)
        with mock.patch.object(vm, 'winpath', side_effect=lambda path: 'C:\\evidence\\' + Path(path).name):
            command = vm.controller_invocation(self.root, args, {'helper': 'C:\\helper.ps1'})
        self.assertIn("-ExpectedVmId '" + identity + "'", command[-1])
        self.assertIn("-ExpectedGuestVmId '" + identity + "'", command[-1])
        self.assertIn('-ExpectedBundleManifestSha256', command[-1])
        ssh = vm.parse_arguments(['--ssh-host', 'alias', '--expected-vm-id', identity.upper()])
        ssh.acceptance_profile_sha256 = 'b' * 64
        ssh_command = vm.controller_invocation(self.root, ssh, pwsh='/usr/bin/pwsh')
        self.assertEqual(ssh.expected_vm_id, identity)
        self.assertEqual(ssh_command[ssh_command.index('-ExpectedGuestVmId') + 1], identity)
        unbound = vm.parse_arguments(['--ssh-host', 'alias'])
        unbound.acceptance_profile_sha256 = 'b' * 64
        self.assertNotIn('-ExpectedGuestVmId',
                         vm.controller_invocation(self.root, unbound, pwsh='/usr/bin/pwsh'))
        for value in ('not-a-guid', '00000000-0000-0000-0000-000000000000'):
            self.assert_arguments_rejected(['--vm-name', 'VM', '--expected-vm-id', value])
            self.assert_arguments_rejected(['--ssh-host', 'alias', '--expected-vm-id', value])

    def test_direct_result_must_match_the_requested_vm_identity(self):
        identity = '12345678-1234-5678-9abc-1234567890ab'
        with self.assertRaisesRegex(ValueError, 'Hyper-V identity binding'):
            vm.verify_result(self.root, self.manifest, self.result, expected_vm_id=identity)
        self.result['transport']['vm_id'] = identity
        self.assertTrue(vm.verify_result(self.root, self.manifest, self.result, expected_vm_id=identity))
        self.result['transport']['vm_id'] = 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee'
        with self.assertRaisesRegex(ValueError, 'Hyper-V identity binding'):
            vm.verify_result(self.root, self.manifest, self.result, expected_vm_id=identity)

    def test_ssh_rejects_credentials_and_unsafe_aliases(self):
        invalid = ('-vm', 'user@vm', 'host:22', 'two words', 'host/guest', 'a' * 129)
        for alias in invalid:
            with self.subTest(alias=alias):
                self.assert_arguments_rejected(['--ssh-host', alias])
        self.assert_arguments_rejected(['--ssh-host', 'darkrenamer-vm', '--credential-helper', 'helper.ps1'])

    def test_ssh_local_pwsh_requires_version_7_4_or_newer(self):
        with mock.patch.object(vm.host_tools, 'resolve_tool', return_value='/usr/bin/pwsh'), \
             mock.patch.object(vm.host_tools.subprocess, 'check_output') as check_output:
            for version in ('7.4', '7.4.0', '7.5.2', '8.0.0'):
                with self.subTest(version=version):
                    check_output.return_value = version + '\n'
                    self.assertEqual(vm.require_pwsh74(), '/usr/bin/pwsh')
            command = check_output.call_args.args[0]
            self.assertIn('$PSVersionTable.PSVersion.ToString()', command)
            self.assertEqual(check_output.call_args.kwargs['timeout'], 10)

    def test_ssh_local_pwsh_rejects_older_or_malformed_versions(self):
        with mock.patch.object(vm.host_tools, 'resolve_tool', return_value='/usr/bin/pwsh'), \
             mock.patch.object(vm.host_tools.subprocess, 'check_output') as check_output:
            for version in ('7.3.9', '7', '8', '7.4.malformed', '7.4-preview.1', 'not-a-version', ''):
                with self.subTest(version=version):
                    check_output.return_value = version + '\n'
                    with self.assertRaisesRegex(RuntimeError, '7.4 or newer'):
                        vm.require_pwsh74()

    def test_host_desktop_calls_hide_only_windows_powershell(self):
        with mock.patch.object(vm.subprocess, 'run') as run:
            vm.windows_host_command('Get-Date')
        command = run.call_args.args[0]
        self.assertEqual(command[:3], [str(vm.POWERSHELL), '-WindowStyle', 'Hidden'])
        self.assertTrue(command[-1].endswith('Get-Date'))

    def test_windows_pwsh_checks_the_complete_engine_version(self):
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm.subprocess, 'check_output') as output:
            for version in ('7.4', '7.4.0', '8.0.0'):
                output.return_value = json.dumps({
                    'version': version, 'edition': 'Core', 'effective_policy': 'RemoteSigned'})
                with self.subTest(version=version):
                    self.assertEqual(vm.require_windows_pwsh74(), vm.WINDOWS_PWSH)
                    self.assertEqual(output.call_args.args[0][1:3], ['-WindowStyle', 'Hidden'])
            for engine in (None, [], '7.4', {}, *(
                {'version': version, 'edition': 'Core', 'effective_policy': 'RemoteSigned'}
                for version in ('7.3.9', '8', '7.4.malformed', None, 7.4)
            ), *(
                {'version': '7.4', 'edition': 'Core', 'effective_policy': policy}
                for policy in ('Bypass', 'Unrestricted', 'AllSigned')
            )):
                output.return_value = json.dumps(engine)
                with self.subTest(engine=engine), self.assertRaisesRegex(RuntimeError, 'Windows PowerShell 7.4'):
                    vm.require_windows_pwsh74()

    def test_candidate_validators_confine_host_interop_settings_to_handoff_child(self):
        source = self.root / 'candidate-source'
        args = SimpleNamespace(candidate_workflow_run='10', candidate_run_attempt='1',
                               candidate_artifact_id='20', candidate_source_sha='a' * 40)
        windows_paths = {str(path): 'C:\\candidate\\' + path.name for path in (
            source, self.root / 'handoff', self.root / 'run.json',
            self.root / 'artifact.json', self.root / 'scripts' / 'validate-release-handoff.ps1',
            self.root / 'scripts' / 'validate-release-candidate-metadata.ps1')}
        inherited_wslenv = ('KEEP/u:GIT_CONFIG_COUNT/l:GIT_CONFIG_KEY_0/p:'
                            'GIT_CONFIG_VALUE_0/u:SECOND')
        with mock.patch.dict(os.environ, {
                'WSLENV': inherited_wslenv, 'GIT_CONFIG_COUNT': '7',
                'GIT_CONFIG_KEY_0': 'unrelated.key', 'GIT_CONFIG_VALUE_0': 'old-value'}), \
             mock.patch.object(vm, 'require_windows_pwsh74', return_value=vm.WINDOWS_PWSH), \
             mock.patch.object(vm, 'winpath', side_effect=lambda path: windows_paths[str(path)]), \
             mock.patch.object(vm.subprocess, 'run') as run:
            artifact_name = vm.run_candidate_validators(
                self.root / 'scripts', source, self.root / 'handoff',
                self.root / 'run.json', self.root / 'artifact.json', args)
            self.assertEqual(os.environ['WSLENV'], inherited_wslenv)
            self.assertEqual(os.environ['GIT_CONFIG_COUNT'], '7')
            self.assertEqual(os.environ['GIT_CONFIG_VALUE_0'], 'old-value')
        self.assertEqual(artifact_name, 'DarkReNamer-dry-run-10-1-windows')
        self.assertEqual(run.call_count, 2)
        handoff_call, metadata_call = run.call_args_list
        for call in (handoff_call, metadata_call):
            self.assertEqual(call.args[0][1:9], [
                '-WindowStyle', 'Hidden', '-NoLogo', '-NoProfile', '-NonInteractive',
                '-ExecutionPolicy', 'Bypass', '-File'])
            self.assertTrue(call.kwargs['check'])
        self.assertEqual(handoff_call.args[0][9:13], [
            windows_paths[str(self.root / 'scripts' / 'validate-release-handoff.ps1')],
            '-SourceRoot', windows_paths[str(source)], '-HandoffRoot'])
        handoff_env = handoff_call.kwargs['env']
        self.assertEqual(handoff_env['GIT_CONFIG_COUNT'], '1')
        self.assertEqual(handoff_env['GIT_CONFIG_KEY_0'], 'safe.directory')
        self.assertEqual(handoff_env['GIT_CONFIG_VALUE_0'], windows_paths[str(source)])
        self.assertEqual(handoff_env['WSLENV'],
                         'KEEP/u:SECOND:GIT_CONFIG_COUNT:GIT_CONFIG_KEY_0:GIT_CONFIG_VALUE_0')
        self.assertNotIn('env', metadata_call.kwargs)

    def test_ssh_plan_uses_local_pwsh_without_windows_host_calls(self):
        output = self.root / 'ssh-output'
        args = vm.parse_arguments(['--ssh-host', 'darkrenamer-vm', '--output', str(output)])
        args.acceptance_profile_sha256 = 'b' * 64
        with mock.patch.object(vm, 'windows_host_defaults', side_effect=AssertionError('Windows host defaults used')), \
             mock.patch.object(vm, 'winpath', side_effect=AssertionError('wslpath used')), \
             mock.patch.object(vm, 'require_pwsh74', return_value='/usr/bin/pwsh'):
            root, defaults, pwsh = vm.prepare_transport(Path('/repo'), args)
            root.mkdir()
            (root / 'bundle.json').write_text(json.dumps(self.manifest))
            command = vm.controller_invocation(root, args, pwsh=pwsh)
        self.assertEqual(root, output)
        self.assertIsNone(defaults)
        self.assertEqual(pwsh, '/usr/bin/pwsh')
        self.assertEqual(command[:6], ['/usr/bin/pwsh', '-NoLogo', '-NoProfile', '-NonInteractive', '-File', str(output / 'run-windows-vm-tests.ps1')])
        self.assertEqual(command[6:], [
            '-BundleRoot', str(output), '-SshHost', 'darkrenamer-vm',
            '-TestTimeoutSeconds', '300', '-ExpectedBundleManifestSha256',
            hashlib.sha256((root / 'bundle.json').read_bytes()).hexdigest(),
            '-TaskKind', 'core', '-AcceptanceProfileId', vm.V2_PROFILE_ID,
            '-AcceptanceProfileSha256', 'b' * 64])

    def test_both_transports_use_the_same_controller(self):
        ssh_args = vm.parse_arguments(['--ssh-host', 'darkrenamer-vm'])
        direct_args = vm.parse_arguments(['--vm-name', 'vm'])
        ssh_args.acceptance_profile_sha256 = 'b' * 64
        direct_args.acceptance_profile_sha256 = 'b' * 64
        root = self.root
        ssh = vm.controller_invocation(root, ssh_args, pwsh='/usr/bin/pwsh')
        with mock.patch.object(vm, 'winpath', side_effect=lambda path: 'C:\\evidence\\' + Path(path).name):
            direct = vm.controller_invocation(root, direct_args, {'helper': 'C:\\helper.ps1'})
        self.assertNotIn('-WindowStyle', ssh)
        self.assertEqual(direct[1:3], ['-WindowStyle', 'Hidden'])
        self.assertIn('run-windows-vm-tests.ps1', ssh[5])
        self.assertIn('run-windows-vm-tests.ps1', direct[-1])
        self.assertIn('-SshHost', ssh)
        self.assertIn('-ExpectedBundleManifestSha256', ssh)
        self.assertIn('-VmName', direct[-1])
        self.assertIn('-ExpectedBundleManifestSha256', direct[-1])

    def test_controller_uses_manifest_digest_frozen_before_observer_preparation(self):
        args = vm.parse_arguments(['--ssh-host', 'darkrenamer-vm'])
        args.acceptance_profile_sha256 = 'b' * 64
        args.expected_bundle_manifest_sha256 = 'a' * 64
        (self.root / 'bundle.json').write_text('{"changed_after_freeze":true}')

        command = vm.controller_invocation(self.root, args, pwsh='/usr/bin/pwsh')

        digest_index = command.index('-ExpectedBundleManifestSha256') + 1
        self.assertEqual(command[digest_index], 'a' * 64)

    def test_v2_controller_receives_frozen_profile_digest(self):
        args = vm.parse_arguments([
            '--ssh-host', 'darkrenamer-vm',
            '--acceptance-profile-id', 'vm-automated-v2-owned-resources'])
        args.acceptance_profile_sha256 = 'b' * 64
        command = vm.controller_invocation(self.root, args, pwsh='/usr/bin/pwsh')
        self.assertEqual(command[command.index('-AcceptanceProfileId') + 1],
                         'vm-automated-v2-owned-resources')
        self.assertEqual(command[command.index('-AcceptanceProfileSha256') + 1], 'b' * 64)

    def test_cli_profile_defaults_to_v2_and_retains_explicit_v1(self):
        self.assertEqual(vm.parse_arguments(['--ssh-host', 'darkrenamer-vm']).acceptance_profile_id,
                         vm.V2_PROFILE_ID)
        self.assertEqual(vm.parse_arguments([
            '--ssh-host', 'darkrenamer-vm', '--acceptance-profile-id', vm.V1_PROFILE_ID
        ]).acceptance_profile_id, vm.V1_PROFILE_ID)
        with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            vm.parse_arguments([
                '--ssh-host', 'darkrenamer-vm', '--acceptance-profile-id', 'unknown'
            ])

    def desktop_lease(self):
        return {'status': 'ready', 'leasePath': 'C:\\Temp\\owned', 'leaseId': 'a' * 32,
                'expectedGuestSid': 'S-1-5-21-1-2-3-1001', 'expectedDpi': 192,
                'expectedDesktopWidth': 3840, 'expectedDesktopHeight': 2160}

    def test_windows_host_compiler_requires_exact_input(self):
        scripts = self.root / 'scripts'
        scripts.mkdir(exist_ok=True)
        (scripts / 'windows_host.rs').write_text('changed', encoding='utf-8')
        with mock.patch.object(subprocess, 'run') as run:
            with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                with vm.desktop_host_tool(self.root):
                    self.fail('modified desktop launcher ran')
            run.assert_not_called()
        tests = self.root / 'host-tests'
        subprocess.run(['rustc', '--edition=2024', '-Dwarnings', '--test',
                        str(SCRIPT_ROOT / 'windows_host.rs'), '-o', str(tests)],
                       cwd=REPOSITORY_ROOT, check=True)
        subprocess.run([str(tests)], check=True)

    def test_native_ssh_controller_uses_the_private_decision_channel(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        args.expected_bundle_manifest_sha256 = 'a' * 64
        args.acceptance_profile_sha256 = 'b' * 64
        shutil.copyfile(SCRIPT_ROOT / 'modules/powershell/controller-poll.ps1', self.root / 'poll.ps1')
        (self.root / 'run-windows-vm-tests.ps1').write_text(r"""
param($BundleRoot, $SshHost, $TestTimeoutSeconds, $ExpectedBundleManifestSha256,
      $TaskKind, $AcceptanceProfileId, $AcceptanceProfileSha256, $ExpectedDesktopSid,
      $NativePollRead, $NativePollWrite)
$ErrorActionPreference = 'Stop'
. (Join-Path $BundleRoot 'poll.ps1')
$source = Open-NativeTaskPipe $NativePollRead In
$reader = [IO.StreamReader]::new($source, [Text.Encoding]::ASCII)
$writer = Open-NativeTaskPipe $NativePollWrite Out
try {
    $PID
    $SshHost
    $TaskKind
    $ExpectedDesktopSid
    $AcceptanceProfileSha256
    $ExpectedBundleManifestSha256
    $task = 'DarkReNamerTests-' + 'a' * 32
    $vm = '12345678-1234-5678-9abc-123456789abc'
    Invoke-NativeController $writer $reader "connect $SshHost 7.4"
    Invoke-NativeController $writer $reader "endpoint Win32NT 7.4.1 admin $vm $vm"
    $plan = Invoke-NativeController $writer $reader "schedule $task 1 $TestTimeoutSeconds 2400 v2"
    if (-not $plan.StartsWith('schedule 2460 -NoProfile ')) { throw 'Invalid task action.' }
    $registration = Invoke-NativeController $writer $reader "register $vm $task $ExpectedDesktopSid"
    if (-not $registration.StartsWith("create $task $ExpectedDesktopSid 18 3 1 0 ")) { throw 'Invalid task policy.' }
    Invoke-NativeController $writer $reader "running $task 10"
    foreach ($state in 'Running', 'Ready') {
        $sample = Resolve-ObserverTaskPollState passed $state 0 10 11
        Get-NativeTaskDecision $sample 10 $writer $reader
    }
    if ((Invoke-NativeController $writer $reader "release $vm $task 10") -cne "unregister $task") { throw 'Wrong task.' }
    if ((Invoke-NativeController $writer $reader "removed $vm $task") -cne "disconnect $vm") { throw 'Wrong session.' }
    Invoke-NativeController $writer $reader "closed $vm $task"
} finally {
    $reader.Dispose()
    $writer.Dispose()
}
""", encoding='utf-8')
        lease = self.desktop_lease()
        with vm.desktop_host_tool(REPOSITORY_ROOT) as host, vm.native_control_channel(host, args) as pipes:
            # This fixture has no VM credentials. Hosted CI can install pwsh under a runner-owned prefix.
            pwsh = shutil.which('pwsh')
            self.assertIsNotNone(pwsh)
            command = vm.ssh_core_invocation(host, args, pwsh, lease, pipes)
            with subprocess.Popen(command, cwd=self.root, pass_fds=pipes, text=True,
                                  env=vm.host_tools.child_environment(), stdout=subprocess.PIPE) as process:
                try:
                    output, _ = process.communicate(timeout=20)
                except subprocess.TimeoutExpired:
                    process.kill()
                    raise
                self.assertEqual(process.returncode, 0)
                self.assertEqual(output.splitlines(), [str(process.pid), 'vm', 'core',
                                 lease['expectedGuestSid'], 'b' * 64, 'a' * 64,
                                 'connect vm yes yes no', 'stage', 'poll', 'wait', 'collect', 'done'])

    def test_native_task_channel_requires_a_collection_and_reaps_failures(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        task = b'DarkReNamerTests-' + b'b' * 32
        instance = b'11111111-2222-3333-4444-555555555555'
        binding = instance + b' ' + task
        setup = [
            (b'connect vm 7.4', b'connect vm yes yes no'),
            (b'endpoint Win32NT 7.4 admin ' + instance + b' ' + instance, b'stage'),
            (b'schedule ' + task + b' 3 ' + str(args.test_timeout_seconds).encode() + b' 2400 v2',
             b'schedule 2460 -NoProfile '),
            (b'register ' + binding + b' S-1-5-21-1-2-3-1001', b'create ' + task),
            (b'running ' + task + b' 10', b'poll'),
        ]

        def start(read, write):
            for message, expected in setup:
                os.write(write, message + b'\n')
                self.assertTrue(os.read(read, 512).startswith(expected))

        with vm.desktop_host_tool(REPOSITORY_ROOT) as host:
            with vm.native_control_channel(host, args) as (read, write):
                start(read, write)
                os.write(write, b'other 10 11 0 passed\n')
                self.assertEqual(os.read(read, 16), b'wait\n')
                os.write(write, b'ready 10 11 1 failed\n')
                self.assertEqual(os.read(read, 16), b'collect\n')
                os.write(write, b'release ' + binding + b' 10\n')
                self.assertEqual(os.read(read, 512), b'unregister ' + task + b'\n')
                os.write(write, b'removed ' + binding + b'\n')
                self.assertEqual(os.read(read, 512), b'disconnect ' + instance + b'\n')
                os.write(write, b'closed ' + binding + b'\n')
                self.assertEqual(os.read(read, 16), b'done\n')
            for message in (b'', b'ready 10 11 0 passed', b'x' * 257, b'ready 10 11 1 passed\n',
                            b'ready 10 11 0 passed\n', b'ready 9 11 0 passed\n'):
                with self.subTest(message=message), self.assertRaisesRegex(RuntimeError, 'authorize'):
                    with vm.native_control_channel(host, args) as (read, write):
                        start(read, write)
                        os.write(write, message)
            with self.assertRaisesRegex(ValueError, 'original failure'):
                with vm.native_control_channel(host, args):
                    raise ValueError('original failure')

    def test_native_rdp_uses_one_host_and_stops_on_controller_failure(self):
        lease = self.desktop_lease()
        helper = r"C:\VM Test's\desktop.ps1"
        args = vm.parse_arguments(['--ssh-host', 'vm', '--desktop-helper', helper])
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
                mock.patch.object(vm, 'windows_host_command', side_effect=AssertionError), \
                mock.patch.object(subprocess, 'run', side_effect=[
                    subprocess.CompletedProcess([], 0, json.dumps(lease)),
                    subprocess.CompletedProcess([], 0),
                    subprocess.CompletedProcess([], 0, '{"status":"stopped"}'),
                    subprocess.CompletedProcess([], 0)]) as call:
            with self.assertRaisesRegex(RuntimeError, 'controller failed'):
                with vm.managed_desktop(args, self.root, host=Path('/private/host')) as active:
                    args.desktop_helper = 'different'
                    args.desktop_scale = 300
                    active.update(leaseId='f' * 32, leasePath=r'C:\other', expectedDpi=288)
                    raise RuntimeError('controller failed')
            interop = dict(cwd='/mnt/c', text=True, check=True, stdout=subprocess.PIPE, timeout=120)
            receipt = ['/private/host', 'desktop-lease', '--evidence-root', str(self.root),
                       '--lease-id', lease['leaseId'], '--desktop-scale', '200', '--stop-status']
            publish = dict(check=True, timeout=30)
            self.assertEqual(call.call_args_list, [
                mock.call(['/private/host', 'desktop-start', '--desktop-helper', helper,
                           '--ssh-host', 'vm', '--desktop-scale', '200'], **interop),
                mock.call(receipt + ['failed', '--expected-dpi', '192'], **publish),
                mock.call(['/private/host', 'desktop-stop', '--desktop-helper', helper,
                           '--lease-path', lease['leasePath'], '--lease-id', lease['leaseId']], **interop),
                mock.call(receipt + ['stopped', '--expected-dpi', '192'], **publish),
            ])

    def test_native_rdp_does_not_retry_failed_start_or_stop(self):
        args = vm.parse_arguments(['--vm-name', 'VM', '--desktop-width', '800', '--desktop-height', '600'])
        lease = dict(self.desktop_lease(), expectedDesktopWidth=800, expectedDesktopHeight=600)
        with vm.desktop_host_tool(REPOSITORY_ROOT) as host:
            for stage in ('start', 'stop'):
                failure = subprocess.TimeoutExpired('helper', 120)
                events = [failure] if stage == 'start' else [json.dumps(lease), failure]
                root = self.root / stage
                root.mkdir()
                with self.subTest(stage=stage), mock.patch.object(vm.Path, 'is_file', return_value=True), \
                        mock.patch.object(vm, 'windows_host_command', side_effect=AssertionError), \
                        mock.patch.object(vm, 'run_desktop_host', side_effect=events) as calls:
                    with self.assertRaises(subprocess.TimeoutExpired):
                        with vm.managed_desktop(args, root, host=host):
                            self.assertEqual(stage, 'stop')
                self.assertEqual(calls.call_count, len(events))
                self.assertEqual(calls.call_args_list[0].args,
                                 (host, 'desktop-start', None, '--vm-name', 'VM', '--desktop-scale', '200',
                                  '--desktop-width', '800', '--desktop-height', '600'))
                receipt = root / 'desktop-lease.json'
                if stage == 'start':
                    self.assertFalse(receipt.exists())
                else:
                    self.assertFalse(json.loads(receipt.read_text())['cleanup_observed'])

    def test_native_lease_matches_compatibility_bytes_and_preserves_failed_publication(self):
        compatibility = self.root / 'compatibility'
        native = self.root / 'native'
        compatibility.mkdir()
        native.mkdir()
        lease_id = self.desktop_lease()['leaseId']
        with vm.desktop_host_tool(REPOSITORY_ROOT) as host:
            for requested, dpi in (((200, None, None), 192),
                                   ((100, 1366, 768), {'실패': [True, '"value"', None]}),
                                   ((200, None, None), None)):
                for stopped in (False, True):
                    vm.write_managed_desktop_lease(compatibility, None, lease_id, requested, dpi,
                                                   stopped=stopped)
                    vm.write_managed_desktop_lease(native, host, lease_id, requested, dpi, stopped=stopped)
                    self.assertEqual((compatibility / 'desktop-lease.json').read_bytes(),
                                     (native / 'desktop-lease.json').read_bytes())
            collision = self.root / 'collision'
            collision.mkdir()
            destination = collision / 'desktop-lease.json'
            destination.mkdir()
            preserved = destination / 'original'
            preserved.write_bytes(b'original')
            result = subprocess.run([str(host), 'desktop-lease', '--evidence-root', str(collision),
                                     '--lease-id', lease_id, '--desktop-scale', '200',
                                     '--stop-status', 'failed', '--expected-dpi', '192'], capture_output=True, text=True)
            self.assertEqual(result.returncode, 1)
            self.assertEqual(preserved.read_bytes(), b'original')
            self.assertEqual(list(collision.iterdir()), [destination])

    def test_native_handshake_uses_compact_compatibility_bytes_and_fresh_uuid_v4(self):
        lease = self.desktop_lease()
        issued = []
        with vm.desktop_host_tool(REPOSITORY_ROOT) as host:
            for _ in range(2):
                native = vm.owned_cleanup_handshake(host, lease)
                nonce = json.loads(native)['nonce']
                self.assertRegex(nonce, r'^[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15}$')
                with mock.patch.object(vm.uuid, 'uuid4', return_value=mock.Mock(hex=nonce)):
                    self.assertEqual(native, vm.owned_cleanup_handshake(None, lease))
                issued.append(nonce)
        self.assertNotEqual(*issued)

    def test_host_literal_round_trip(self):
        values = ["user's file", "사용자’s ‘VM’", "a‚b‛c", "literal $(text)"]
        script = '@(' + ','.join(map(vm.psquote, values)) + ') | ConvertTo-Json -Compress'
        actual = subprocess.check_output(
            ['pwsh', '-NoProfile', '-NonInteractive', '-Command', script], text=True, timeout=20)
        self.assertEqual(json.loads(actual), values)

    def test_managed_desktop_is_default_and_binds_transport_selector(self):
        for selector in (['--ssh-host', 'vm-alias'], ['--vm-name', 'VM']):
            args = vm.parse_arguments(selector)
            self.assertEqual(args.desktop_mode, 'rdp')
            with mock.patch.object(vm.Path, 'is_file', return_value=True), \
                 mock.patch.object(vm, 'windows_host_command', side_effect=[
                     json.dumps(self.desktop_lease()), '{"status":"stopped"}']) as host:
                with vm.managed_desktop(args) as lease:
                    self.assertEqual(lease['expectedDpi'], 192)
                start, stop = [call.args[0] for call in host.call_args_list]
                self.assertIn('-ExpectedSshHost' if args.ssh_host else '-ExpectedVmName', start)
                self.assertIn('-LeaseId', stop)

    def test_managed_desktop_passes_and_checks_requested_geometry(self):
        args = vm.parse_arguments([
            '--ssh-host', 'vm', '--desktop-scale', '100',
            '--desktop-width', '800', '--desktop-height', '600'])
        lease = self.desktop_lease()
        lease.update(expectedDpi=96, expectedDesktopWidth=800, expectedDesktopHeight=600)
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', side_effect=[
                 json.dumps(lease), '{"status":"stopped"}']) as host:
            with vm.managed_desktop(args) as actual:
                self.assertEqual(actual['expectedDesktopWidth'], 800)
            self.assertIn('-DesktopWidth 800 -DesktopHeight 600', host.call_args_list[0].args[0])

        lease['expectedDesktopWidth'] = 801
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', side_effect=[
                 json.dumps(lease), '{"status":"stopped"}']):
            with self.assertRaisesRegex(ValueError, 'geometry'):
                with vm.managed_desktop(args):
                    self.fail('Mismatched geometry reached the controller')

    def test_managed_desktop_persists_distinct_actual_lease_lifecycle(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        observed = []
        for index, lease_id in enumerate(('a' * 32, 'b' * 32)):
            evidence = self.root / ('lease-' + str(index))
            evidence.mkdir()
            lease = self.desktop_lease()
            lease['leaseId'] = lease_id
            with mock.patch.object(vm.Path, 'is_file', return_value=True), \
                 mock.patch.object(vm, 'windows_host_command', side_effect=[
                     json.dumps(lease), '{"status":"stopped"}']):
                with vm.managed_desktop(args, evidence):
                    pending = json.loads((evidence / 'desktop-lease.json').read_text())
                    self.assertEqual(pending['stop_status'], 'failed')
                    self.assertFalse(pending['cleanup_observed'])
            document = json.loads((evidence / 'desktop-lease.json').read_text())
            self.assertEqual(document, {
                'schema_version': 1,
                'mode': 'managed-rdp',
                'lease_id': lease_id,
                'requested_scale': 200,
                'requested_width': None,
                'requested_height': None,
                'expected_dpi': 192,
                'start_status': 'ready',
                'stop_status': 'stopped',
                'cleanup_observed': True,
            })
            observed.append(document['lease_id'])
        self.assertEqual(len(set(observed)), 2)

    def test_ordinary_desktop_rejects_contradictory_stop_binding(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        for mismatch in ({'leaseId': 'f' * 32}, {'lifecycleStatus': 'open'}):
            with self.subTest(mismatch=mismatch), mock.patch.object(vm.Path, 'is_file', return_value=True), \
                    mock.patch.object(vm, 'windows_host_command', side_effect=[
                        json.dumps(self.desktop_lease()), json.dumps({'status': 'stopped', **mismatch})]):
                with self.assertRaisesRegex(RuntimeError, 'cleanup'):
                    with vm.managed_desktop(args):
                        pass

    def test_owned_desktop_preserves_raw_stop_and_requires_exact_closed_lease(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        lease = self.desktop_lease()
        lease['processId'] = 1234
        response = {'status': 'stopped', 'lifecycleStatus': 'closed',
                    'leaseId': lease['leaseId'], 'processId': lease['processId']}
        for index, stop in enumerate((response, {**response, 'leaseId': 'f' * 32})):
            evidence = self.root / ('owned-lease-' + str(index))
            evidence.mkdir()
            start_raw, stop_raw = json.dumps(lease), json.dumps(stop)
            with mock.patch.object(vm.Path, 'is_file', return_value=True), \
                 mock.patch.object(vm, 'windows_host_command',
                                   side_effect=[start_raw, stop_raw]):
                if index:
                    with self.assertRaisesRegex(RuntimeError, 'cleanup'):
                        with vm.managed_desktop(args, evidence, capture_closure=True):
                            pass
                else:
                    with vm.managed_desktop(args, evidence, capture_closure=True):
                        pass
            self.assertEqual((evidence / 'desktop-start-response.json').read_text(), start_raw)
            self.assertEqual((evidence / 'desktop-stop-response.json').read_text(), stop_raw)
            document = json.loads((evidence / 'desktop-lease.json').read_text())
            self.assertIs(document['cleanup_observed'], index == 0)

    def test_owned_cleanup_signal_follows_managed_desktop_closure(self):
        args = vm.parse_arguments([
            '--ssh-host', 'vm', '--acceptance-profile-id', vm.V1_PROFILE_ID
        ])
        original = {'guest_cleanup': False, 'raw_cleanup': {
            'unexpected_runner_tasks_after_delete': None,
            'unexpected_runner_processes_after_delete': None,
        }}
        original_path = self.root / 'original-transport.json'
        original_path.write_text(json.dumps(original))
        receipt_path = self.root / 'owned-cleanup-strict-failure-preservation.json'
        receipt_path.write_text(json.dumps({
            'schema_version': 1,
            'kind': 'owned_cleanup_strict_failure_preservation',
            'nonce': 'b' * 32,
            'desktop_lease_id': 'a' * 32,
            'original_transport': {'file': 'original-transport.json',
                                   'sha256': vm.sha256(original_path)},
        }))
        (self.root / 'result.json').write_text(json.dumps({'gui': {'window_dpi': 192}}))
        events = []

        @contextmanager
        def desktop_context(_args, _root):
            events.append('start')
            yield self.desktop_lease()
            (self.root / 'desktop-lease.json').write_text(json.dumps({
                'mode': 'managed-rdp', 'lease_id': 'a' * 32, 'stop_status': 'stopped',
                'cleanup_observed': True,
            }))
            events.append('closed')

        process = mock.Mock()
        process.poll.return_value = None
        process.wait.side_effect = lambda timeout: events.append('reaped') or 0
        with mock.patch.object(vm, 'managed_desktop', side_effect=desktop_context), \
             mock.patch.object(vm, 'controller_invocation', return_value=['pwsh']), \
             mock.patch.object(vm.uuid, 'uuid4', return_value=mock.Mock(hex='b' * 32)), \
             mock.patch.object(vm.subprocess, 'Popen', return_value=process) as spawn:
            vm.run_controller(self.root, args)
        self.assertEqual(events, ['start', 'closed', 'reaped'])
        binding = json.loads(spawn.call_args.kwargs['env']['DR_VM_OWNED_CLEANUP_HANDSHAKE'])
        self.assertEqual(binding['lease_id'], 'a' * 32)
        self.assertEqual(binding['sid'], self.desktop_lease()['expectedGuestSid'])
        signal = json.loads((self.root / 'owned-cleanup-desktop-closed.json').read_text())
        self.assertEqual(signal['nonce'], 'b' * 32)
        self.assertEqual(signal['preservation_sha256'], vm.sha256(receipt_path))
        (self.root / 'owned-cleanup-desktop-closed.json').unlink()
        with mock.patch.object(vm, 'managed_desktop', side_effect=desktop_context), \
             mock.patch.object(vm, 'controller_invocation', return_value=['pwsh']), \
             mock.patch.object(vm.uuid, 'uuid4', return_value=mock.Mock(hex='c' * 32)), \
             mock.patch.object(vm.subprocess, 'Popen', return_value=process):
            with self.assertRaisesRegex(ValueError, 'issued handshake'):
                vm.run_controller(self.root, args)
        self.assertFalse((self.root / 'owned-cleanup-desktop-closed.json').exists())

    def test_managed_direct_exports_only_the_current_handshake_to_windows(self):
        args = vm.parse_arguments(['--vm-name', 'fixture'])
        key = 'DR_VM_OWNED_CLEANUP_HANDSHAKE'
        inherited = 'KEEP/p:' + key.lower() + '/p:OTHER/u:' + key + '/l'
        process = mock.Mock()
        process.poll.return_value = 0
        process.wait.return_value = 0
        with mock.patch.dict(os.environ, {'WSLENV': inherited, key: 'stale'}), \
                mock.patch.object(vm, 'managed_desktop', return_value=vm.nullcontext(self.desktop_lease())), \
                mock.patch.object(vm.subprocess, 'Popen', return_value=process) as spawn:
            vm.run_managed_controller(self.root, args, lambda lease: ['fixture'],
                                      cwd=self.root, output=self.root)
            child = spawn.call_args.kwargs['env']
            self.assertEqual(child['WSLENV'], 'KEEP/p:OTHER/u:' + key + '/w')
            self.assertEqual(json.loads(child[key])['lease_id'], self.desktop_lease()['leaseId'])
            self.assertEqual((os.environ['WSLENV'], os.environ[key]), (inherited, 'stale'))

    def test_existing_desktop_has_no_owned_cleanup_handshake(self):
        args = vm.parse_arguments(['--ssh-host', 'vm', '--desktop-mode', 'existing'])
        process = mock.Mock()
        process.poll.return_value = 0
        process.wait.return_value = 0
        with mock.patch.dict(os.environ, {'DR_VM_OWNED_CLEANUP_HANDSHAKE': 'stale'}), \
             mock.patch.object(vm, 'controller_invocation', return_value=['pwsh']), \
             mock.patch.object(vm.subprocess, 'Popen', return_value=process) as spawn:
            vm.run_controller(self.root, args)
        self.assertNotIn('DR_VM_OWNED_CLEANUP_HANDSHAKE', spawn.call_args.kwargs['env'])

    def test_controller_wait_deadline_reaps_exact_spawned_child(self):
        args = vm.parse_arguments(['--ssh-host', 'vm', '--desktop-mode', 'existing'])
        process = mock.Mock()
        process.poll.return_value = None
        process.wait.side_effect = [subprocess.TimeoutExpired(['pwsh'], 190), 0]
        with mock.patch.object(vm, 'controller_invocation', return_value=['pwsh']), \
             mock.patch.object(vm.subprocess, 'Popen', return_value=process), \
             mock.patch.object(vm.time, 'monotonic', side_effect=[0, 3001]):
            with self.assertRaisesRegex(RuntimeError, 'bounded execution wait'):
                vm.run_controller(self.root, args)
        process.terminate.assert_called_once_with()
        self.assertEqual([call.kwargs['timeout'] for call in process.wait.call_args_list],
                         [190, 10])

    def test_exclusive_cleanup_evidence_rejects_oversize_before_creating_file(self):
        pwsh = shutil.which('pwsh')
        if pwsh is None:
            self.skipTest('PowerShell 7 is unavailable')
        source = REPOSITORY_ROOT / 'scripts/modules/powershell/controller-entry.psm1'
        script = r'''
            $tokens=$null; $errors=$null
            $ast=[Management.Automation.Language.Parser]::ParseFile(
                $env:VM_RUNNER_SOURCE,[ref]$tokens,[ref]$errors)
            if ($errors.Count -ne 0) { throw 'Controller parse failed.' }
            $functions=@($ast.FindAll({param($node)
                $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                $node.Name -ceq 'Write-DrControllerExclusiveJson'
            },$true))
            if ($functions.Count -ne 1) { throw 'Exclusive writer was not found.' }
            . ([scriptblock]::Create($functions[0].Extent.Text))
            try {
                Write-DrControllerExclusiveJson -Path $env:VM_RUNNER_OUTPUT `
                    -Value @{ payload=('x'*128) } -MaximumBytes 64
                throw 'Oversized JSON was accepted.'
            } catch {
                if ($_.Exception.Message -notlike '*byte bound*') { throw }
            }
            if (Test-Path -LiteralPath $env:VM_RUNNER_OUTPUT) {
                throw 'Oversized JSON created evidence.'
            }
            if (@(Get-ChildItem -LiteralPath (Split-Path $env:VM_RUNNER_OUTPUT) `
                    -Filter '*.new-*').Count -ne 0) {
                throw 'Oversized JSON created temporary evidence.'
            }
            Write-DrControllerExclusiveJson -Path $env:VM_RUNNER_OUTPUT `
                -Value @{ payload='ok' } -MaximumBytes 64
            if (-not (Test-Path -LiteralPath $env:VM_RUNNER_OUTPUT)) {
                throw 'Bounded JSON was not published.'
            }
        '''
        subprocess.run([pwsh, '-NoProfile', '-NonInteractive', '-Command', script],
                       check=True, capture_output=True, text=True, timeout=20,
                       env={**os.environ, 'VM_RUNNER_SOURCE': str(source),
                            'VM_RUNNER_OUTPUT': str(self.root / 'bounded.json')})

    def test_existing_desktop_never_calls_windows_host(self):
        args = vm.parse_arguments(['--ssh-host', 'vm', '--desktop-mode', 'existing'])
        with mock.patch.object(vm, 'windows_host_command', side_effect=AssertionError):
            with vm.managed_desktop(args) as lease:
                self.assertIsNone(lease)

    def test_desktop_stops_after_controller_failure(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', side_effect=[
                 json.dumps(self.desktop_lease()), '{"status":"stopped"}']) as host:
            with self.assertRaisesRegex(RuntimeError, 'controller failed'):
                with vm.managed_desktop(args):
                    raise RuntimeError('controller failed')
            self.assertEqual(host.call_count, 2)

    def test_desktop_stops_when_initial_lease_evidence_cannot_be_written(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', side_effect=[
                 json.dumps(self.desktop_lease()), '{"status":"stopped"}']) as host, \
             mock.patch.object(vm, 'write_desktop_lease_document',
                               side_effect=[OSError('lease write failed'), None]) as write:
            with self.assertRaisesRegex(OSError, 'lease write failed'):
                with vm.managed_desktop(args):
                    self.fail('Failed evidence write reached the controller')
            self.assertEqual(host.call_count, 2)
            self.assertIn('-Action Stop', host.call_args_list[-1].args[0])
            self.assertTrue(write.call_args.args[1]['cleanup_observed'])

    def test_invalid_desktop_identity_is_stopped_before_controller(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        lease = self.desktop_lease()
        lease['expectedGuestSid'] = 'wrong'
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', side_effect=[
                 json.dumps(lease), '{"status":"stopped"}']) as host:
            with self.assertRaisesRegex(ValueError, 'identity or DPI'):
                with vm.managed_desktop(args):
                    self.fail('Invalid desktop reached controller')
            self.assertEqual(host.call_count, 2)

    def test_malformed_lease_never_requests_arbitrary_cleanup(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        lease = self.desktop_lease()
        lease['leaseId'] = '../other'
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', return_value=json.dumps(lease)) as host:
            with self.assertRaisesRegex(ValueError, 'invalid lease'):
                with vm.managed_desktop(args):
                    self.fail('Invalid lease reached controller')
            self.assertEqual(host.call_count, 1)

    def test_cleanup_failure_fails_desktop_context(self):
        args = vm.parse_arguments(['--ssh-host', 'vm'])
        evidence = self.root / 'failed-lease'
        evidence.mkdir()
        with mock.patch.object(vm.Path, 'is_file', return_value=True), \
             mock.patch.object(vm, 'windows_host_command', side_effect=[
                 json.dumps(self.desktop_lease()), '{"status":"failed"}']):
            with self.assertRaisesRegex(RuntimeError, 'cleanup'):
                with vm.managed_desktop(args, evidence):
                    pass
        document = json.loads((evidence / 'desktop-lease.json').read_text())
        self.assertEqual(document['stop_status'], 'failed')
        self.assertFalse(document['cleanup_observed'])


if __name__ == '__main__':
    unittest.main()
