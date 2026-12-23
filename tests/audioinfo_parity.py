#!/usr/bin/env python3
# Reuse tests/test_audioinfo.py's 72-item suite against a Rust host binary.
# Usage (Linux/WSL): python3 tests/audioinfo_parity.py <path-to-audioinfo-rs-host-bin>
import os, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUST_BIN = os.path.abspath(sys.argv[1])
src = open(os.path.join(ROOT, 'tests', 'test_audioinfo.py'), encoding='utf-8').read()
start = src.index('def build(out, data):')
end = src.index("os.chmod(hrir, 0o755)") + len("os.chmod(hrir, 0o755)")
patch = '''def build(out, data):
    with open(out, 'w') as f:
        f.write('#!/bin/bash\\n')
        f.write('export SOCKET_NAME="%s"\\n' % name)
        f.write('export APP_DATA="%s"\\n' % data)
        for k, v in [('DUMPSYS', fake), ('APP_PROCESS', app), ('MUSIC', music),
                     ('PROC', w + '/proc'), ('LOGCAT', w + '/logcat'), ('LOGS_DIR', w + '/logs'),
                     ('SETPROP', sp_bin), ('MODULE_CONF', cfile), ('SH', '/bin/bash'),
                     ('HRIR_SH', hrir)]:
            f.write('export %s="%s"\\n' % (k, v))
        f.write('exec "%s" "$@"\\n' % RUST_BIN)
    os.chmod(out, 0o755)
build(w + '/audioinfo', w + '/app')
'''
src = src[:start] + patch + '\n' + src[end:].replace('def build(out, data):', 'def _unused_build(out, data):', 1).replace("build(exe, w + '/app')", 'pass')
src = src.replace("src = sys.argv[1]", "RUST_BIN = globals()['RUST_BIN']; src = 'dummy'", 1)
exec(compile(src, os.path.join(ROOT, 'tests', 'test_audioinfo.py'), 'exec'), globals())
