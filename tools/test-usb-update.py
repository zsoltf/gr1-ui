#!/usr/bin/env python3
"""Exercise archive layout and boot routing with inert hosts, never an engine."""
import importlib.util
import io
from pathlib import Path
import os
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('usb', Path(__file__).with_name('usb-update.py'))
usb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(usb)


class UsbChecks(unittest.TestCase):
    def test_update_retains_stock_and_uses_updater_root_layout(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stock = {'grui/run.sh': b'original launcher\n', 'grui/graphics': b'inert vendor data',
                     'root/rungr.new': b'original startup\n', 'etc/example': b'original config\n'}
            with tarfile.open(root / 'stock.tgz', 'w:gz') as t:
                for name, data in stock.items():
                    member = tarfile.TarInfo(name)
                    member.size, member.mode = len(data), 0o755
                    t.addfile(member, io.BytesIO(data))
            payload = {name: (b'inert authored payload', 0o755) for name in usb.RUNTIME}
            payload['SOURCE_REVISION'] = (b'a' * 40 + b'\n', 0o644)
            with patch.object(usb.core, 'prepare_files', return_value=payload):
                result = usb.prepare(root / 'unused', root / 'stock.tgz', root / 'update.tgz')
            self.assertEqual(result['filename'], 'gr1_firmware_3.4.4_ui_aaaaaaa.tgz')
            with tarfile.open(root / 'update.tgz') as t:
                files = {m.name: t.extractfile(m).read() for m in t}
            for name, data in stock.items():
                self.assertEqual(files['grui/run-stock.sh' if name == 'grui/run.sh' else name], data)
            self.assertEqual(files['grui/run.sh'], usb.LAUNCHER)
            self.assertIn('grui/gr1-ui/gr1-ui', files)
            self.assertFalse(any(name.startswith('gr1-ui/') for name in files))

    def test_boot_selects_one_host_and_preserves_usb_recovery(self):
        # Substitute only machine paths and external hardware/checksum commands.
        # Both hosts print an identity; no vendor or ARM code is executed.
        # (name, file on the stick, healthy runtime, arch, board, revision, host, log_snippet)
        plus = 'Raspberry Pi 3 Model B Plus Rev 1.3'
        cases = [
            ('normal', None, True, 'armv7l', plus, 'a020d3', 'new', None),
            ('recovery', usb.RECOVERY_NAME, True, 'armv7l', plus, 'a020d3', 'stock', None),
            ('update file left on the stick', 'gr1_firmware_3.4.4_ui_bbbbbbb.tgz', True, 'armv7l', plus, 'a020d3', 'new', None),
            ('damaged', None, False, 'armv7l', plus, 'a020d3', 'stock', 'gr1-ui: FAILED'),
            ('Pi 3 Model B', None, True, 'armv7l', 'Raspberry Pi 3 Model B Rev 1.2', 'a02082', 'new', None),
            ('Pi 3B via cpuinfo revision without model file', None, True, 'armv7l', None, '1a22082', 'new', None),
            ('Pi 4 Model B', None, True, 'armv7l', 'Raspberry Pi 4 Model B Rev 1.4', 'b03114', 'new', None),
            ('Compute Module 3', None, True, 'armv7l', 'Raspberry Pi Compute Module 3 Rev 1.0', 'a020a0', 'new', None),
            ('Compute Module 3 Plus via revision', None, True, 'armv7l', None, 'a02100', 'new', None),
            ('Pi Zero 2', None, True, 'armv7l', 'Raspberry Pi Zero 2 W Rev 1.0', '902120', 'new', None),
            ('64-bit kernel with 32-bit userland', None, True, 'aarch64', plus, 'a020d3', 'new', None),
            ('Pi 1 Model B armv6l', None, True, 'armv6l', 'Raspberry Pi Model B Rev 2', '000e', 'stock', 'found armv6l'),
            ('Pi 2 Model B', None, True, 'armv7l', 'Raspberry Pi 2 Model B Rev 1.1', 'a01041', 'stock', 'Raspberry Pi 2 Model B Rev 1.1'),
            ('Pi 3 Model A Plus', None, True, 'armv7l', 'Raspberry Pi 3 Model A Plus Rev 1.0', '9020e0', 'stock', 'Raspberry Pi 3 Model A Plus'),
        ]
        for name, marker, healthy, arch, board, rev, expected, log_snippet in cases:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                for folder in ('gr1-ui', 'bin', 'usb/.usb0', 'block', 'shm', 'internal'):
                    (root / folder).mkdir(parents=True)
                drive = root / 'usb/.usb0'
                if marker:
                    (drive / marker).touch()
                if board is not None:
                    (root / 'model').write_bytes(board.encode() + b'\0')
                (root / 'cpuinfo').write_text(f'Hardware\t: BCM2835\nRevision\t: {rev}\n')
                (root / 'mounts').write_text(f'/dev/mmcblk0p2 / ext4 rw 0 0\n'
                                             f'/dev/sda1 {drive} vfat rw 0 0\n')
                (root / 'run-stock.sh').write_text('#!/bin/sh\necho stock\n')
                new = root / 'gr1-ui/run-device.sh'
                new.write_text('#!/bin/sh\necho new\n')
                new.chmod(0o755)
                sha_body = 'exit 0' if healthy else 'echo "gr1-ui: FAILED"; exit 1'
                for command, body in {'uname': f'echo {arch}', 'sleep': ':',
                                      'sha256sum': sha_body}.items():
                    file = root / 'bin' / command
                    file.write_text('#!/bin/sh\n' + body + '\n')
                    file.chmod(0o755)
                launcher = usb.LAUNCHER.decode().replace('/home/sysop/GR-1/grui', str(root))
                for path, local in (('/proc/device-tree/model', 'model'), ('/proc/cpuinfo', 'cpuinfo'),
                                    ('/media/usb', 'usb'), ('/media/internal', 'internal'),
                                    ('/proc/mounts', 'mounts'), ('/sys/block', 'block'),
                                    ('/dev/shm', 'shm')):
                    launcher = launcher.replace(path, str(root / local))
                (root / 'run.sh').write_text(launcher)
                env = dict(os.environ, PATH=str(root / 'bin') + ':' + os.environ['PATH'])
                result = subprocess.run(['/bin/sh', str(root / 'run.sh')], env=env,
                                        capture_output=True, text=True, timeout=5)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.strip(), expected)
                stick_log = drive / 'gr1-phoenix-log.txt'
                internal_log = root / 'internal/gr1-phoenix-log.txt'
                self.assertEqual(stick_log.exists(), log_snippet is not None)
                self.assertEqual(internal_log.exists(), log_snippet is not None)
                if log_snippet is not None:
                    self.assertIn(log_snippet, stick_log.read_text())
                    self.assertEqual(internal_log.read_text(), stick_log.read_text())

    def test_recovery_stick_collects_prior_internal_failure_log(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for folder in ('gr1-ui', 'bin', 'usb/.usb0', 'block', 'shm', 'internal'):
                (root / folder).mkdir(parents=True)
            drive = root / 'usb/.usb0'
            (drive / usb.RECOVERY_NAME).touch()
            (root / 'internal/gr1-phoenix-log.txt').write_text('prior stickless failure log\n')
            (root / 'mounts').write_text(f'/dev/sda1 {drive} vfat rw 0 0\n')
            (root / 'run-stock.sh').write_text('#!/bin/sh\necho stock\n')
            launcher = usb.LAUNCHER.decode().replace('/home/sysop/GR-1/grui', str(root))
            for path, local in (('/media/usb', 'usb'), ('/media/internal', 'internal'),
                                ('/proc/mounts', 'mounts'), ('/sys/block', 'block'),
                                ('/dev/shm', 'shm')):
                launcher = launcher.replace(path, str(root / local))
            (root / 'run.sh').write_text(launcher)
            result = subprocess.run(['/bin/sh', str(root / 'run.sh')],
                                    capture_output=True, text=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.strip(), 'stock')
            self.assertEqual((drive / 'gr1-phoenix-log.txt').read_text(), 'prior stickless failure log\n')

    def test_an_error_or_crash_falls_back_to_stock_with_a_log(self):
        # (name, Phoenix stand-in, hosts, log header or None for no log, extra snippet)
        cases = [
            ('error',
             'echo new\necho "GR-1 Phoenix: Missing sample" > "$GR1_PHOENIX_ERROR_FILE"\n'
             'echo "GR-1 Phoenix: Missing sample" >&2\nexit 1\n',
             ['new', 'stock'], 'status 1', 'GR-1 Phoenix: Missing sample'),
            ('crash', 'echo new\nkill -SEGV $$\n', ['new', 'stock'], 'status 139 (SIGSEGV)', None),
            ('sigill', 'echo new\nkill -ILL $$\n', ['new', 'stock'], 'status 132 (SIGILL', None),
            ('quit', 'echo new\n', ['new'], None, None),
            ('stopped from outside', 'echo new\nkill -TERM $$\n', ['new'], None, None),
        ]
        shell = '/bin/dash' if Path('/bin/dash').exists() else '/bin/sh'
        for name, phoenix, hosts, status, extra in cases:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                for folder in ('gr1-ui', 'bin', 'usb/.usb0', 'usb/.usb1', 'block', 'shm', 'internal'):
                    (root / folder).mkdir(parents=True)
                (root / 'model').write_bytes(b'Raspberry Pi 3 Model B Rev 1.2\0')
                (root / 'cpuinfo').write_text('Revision\t: a02082\n')
                (root / 'mounts').write_text(f'/dev/mmcblk0p2 / ext4 rw 0 0\n'
                                             f'/dev/sda1 {root}/usb/.usb0 vfat rw 0 0\n')
                (root / 'run-stock.sh').write_text('#!/bin/sh\necho stock\n')
                (root / 'gr1-ui/SOURCE_REVISION').write_text('c' * 40 + '\n')
                new = root / 'gr1-ui/run-device.sh'
                new.write_text('#!/bin/sh\n' + phoenix)
                new.chmod(0o755)
                for command, body in {'uname': 'echo armv7l', 'sleep': ':', 'sha256sum': 'exit 0'}.items():
                    file = root / 'bin' / command
                    file.write_text('#!/bin/sh\n' + body + '\n')
                    file.chmod(0o755)
                launcher = usb.LAUNCHER.decode().replace('/home/sysop/GR-1/grui', str(root))
                for path, local in (('/proc/device-tree/model', 'model'), ('/proc/cpuinfo', 'cpuinfo'),
                                    ('/media/usb', 'usb'), ('/media/internal', 'internal'),
                                    ('/proc/mounts', 'mounts'), ('/sys/block', 'block'),
                                    ('/dev/shm', 'shm')):
                    launcher = launcher.replace(path, str(root / local))
                (root / 'run.sh').write_text(launcher)
                env = dict(os.environ, PATH=str(root / 'bin') + ':' + os.environ['PATH'])
                result = subprocess.run([shell, str(root / 'run.sh')], env=env,
                                        capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.split(), hosts)
                stick = root / 'usb/.usb0/gr1-phoenix-log.txt'
                internal = root / 'internal/gr1-phoenix-log.txt'
                self.assertFalse((root / 'usb/.usb1/gr1-phoenix-log.txt').exists())
                self.assertEqual(stick.exists(), status is not None)
                self.assertEqual(internal.exists(), status is not None)
                if status is not None:
                    text = stick.read_text()
                    self.assertTrue(text.startswith(f'GR-1 Phoenix stopped ({status}'), text)
                    self.assertIn('c' * 40, text)
                    self.assertIn('Raspberry Pi 3 Model B Rev 1.2', text)
                    self.assertIn('/dev/mmcblk0p2 / ext4', text)  # SD card and data partition mounts
                    if extra:
                        self.assertIn(extra, text)
                    self.assertEqual(internal.read_text(), text)

    def test_boot_waits_for_a_late_usb_mount(self):
        # The GR-1's usbmount mounts sda1 about five seconds after the launcher
        # starts, and skips sda1 EFI partitions on GPT sticks while mounting sda2.
        cases = [
            ('late marker', ['sda1'], 'sda1', 6, True, 'stock', 6),
            ('gpt stick with unmounted efi partition', ['sda1', 'sda2'], 'sda2', 6, False, 'new', 6),
            ('never mounted', ['sda1'], 'sda1', None, False, 'new', 10),
            ('whole-disk stick', [], None, 6, True, 'stock', 6),
            ('no stick', None, None, None, False, 'new', 0),
        ]
        for name, parts, mounted_part, mount_at, has_marker, expected, sleeps in cases:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                for folder in ('gr1-ui', 'bin', 'usb/.usb0', 'block', 'shm', 'internal'):
                    (root / folder).mkdir(parents=True)
                if parts is not None:
                    (root / 'block/sda').mkdir()
                    for p in parts:
                        (root / 'block/sda' / p).mkdir()
                device = '/dev/' + (mounted_part or 'sda')
                (root / 'mounts').write_text('/dev/mmcblk0p2 / ext4 rw 0 0\n')
                (root / 'model').write_text('Raspberry Pi 3 Model B Plus Rev 1.3')
                (root / 'cpuinfo').write_text('Revision\t: a020d3\n')
                (root / 'run-stock.sh').write_text('#!/bin/sh\necho stock\n')
                new = root / 'gr1-ui/run-device.sh'
                new.write_text('#!/bin/sh\necho new\n')
                new.chmod(0o755)
                marker_cmd = f' touch {root}/usb/.usb0/{usb.RECOVERY_NAME};' if has_marker else ''
                mount = (f'[ "$n" -lt {mount_at} ] || {{ echo "{device} {root}/usb/.usb0 vfat rw 0 0" >> {root}/mounts;'
                         f'{marker_cmd} }}') if mount_at else ':'
                sleep = (f'n=$(($(cat {root}/sleeps 2>/dev/null || echo 0) + 1)); echo $n > {root}/sleeps\n'
                         + mount)
                for command, body in {'uname': 'echo armv7l', 'sleep': sleep,
                                      'sha256sum': 'exit 0'}.items():
                    file = root / 'bin' / command
                    file.write_text('#!/bin/sh\n' + body + '\n')
                    file.chmod(0o755)
                launcher = usb.LAUNCHER.decode().replace('/home/sysop/GR-1/grui', str(root))
                for path, local in (('/proc/device-tree/model', 'model'), ('/proc/cpuinfo', 'cpuinfo'),
                                    ('/media/usb', 'usb'), ('/media/internal', 'internal'),
                                    ('/proc/mounts', 'mounts'), ('/sys/block', 'block'),
                                    ('/dev/shm', 'shm')):
                    launcher = launcher.replace(path, str(root / local))
                (root / 'run.sh').write_text(launcher)
                env = dict(os.environ, PATH=str(root / 'bin') + ':' + os.environ['PATH'])
                result = subprocess.run(['/bin/sh', str(root / 'run.sh')], env=env,
                                        capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.strip(), expected)
                count = int((root / 'sleeps').read_text()) if (root / 'sleeps').exists() else 0
                self.assertEqual(count, sleeps)


if __name__ == '__main__':
    unittest.main(verbosity=2)
