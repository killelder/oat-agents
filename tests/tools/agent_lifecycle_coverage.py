#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 oat-agents contributors
"""Compare an archived baseline with added lifecycle tests, without changing the checkout."""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile

BASELINE = 'cb9bab181657c3132691ec24069dc18c4fc6b869'
SOURCES = [
    'src/commands/meta.rs', 'src/commands/role.rs', 'src/commands/dispatch.rs',
    'src/commands/run.rs', 'src/launch/mod.rs', 'src/concurrency.rs',
    'src/worktree.rs', 'src/store.rs', 'src/session/tmux.rs',
]
ADDED_TEST_FILES = [
    'tests/lifecycle.rs', 'tests/agent_lifecycle_regressions.rs',
    'tests/agent_lifecycle_cleanup.rs',
]
EXPECTED_FAILURES = {
    'a_closed_run_rejects_an_unlimited_role_without_launching',
    'a_closed_run_rejects_a_limited_role_without_leaving_a_stuck_queue',
    'a_failed_tmux_launch_removes_its_fresh_worktree_and_branch_and_allows_retry',
    'a_completion_report_can_be_retried_after_an_inbox_write_failure',
}


def capture(args, cwd=None, env=None):
    return subprocess.check_output(args, cwd=cwd, env=env, text=True).strip()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True,
                        help='New output directory; existing directories are never overwritten.')
    parser.add_argument('--jobs', type=int, default=2)
    parser.add_argument('--target-dir', type=Path, help='Optional dedicated coverage build cache.')
    args = parser.parse_args()
    require(args.jobs > 0, '--jobs must be positive')
    root = Path(capture(['git', 'rev-parse', '--show-toplevel'])).resolve()
    output = args.output.resolve()
    require(not output.exists(), 'Choose a new --output directory to preserve earlier evidence.')
    output.mkdir(parents=True)
    scratch = Path(tempfile.mkdtemp(prefix='oat-lifecycle-coverage-'))
    project = scratch / 'project'
    project.mkdir()
    archive = subprocess.check_output(['git', 'archive', BASELINE], cwd=root)
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(project, filter='data')
    # The only overlay is test code. All source and dependency inputs stay at the baseline.
    product_files = [p for directory in ['src', 'plugins']
                     for p in (project / directory).rglob('*') if p.is_file()]
    product_files += [project / n for n in ['Cargo.toml', 'Cargo.lock', 'build.rs']]
    for baseline_file in product_files:
        relative = baseline_file.relative_to(project)
        require(digest(baseline_file) == digest(root / relative), f'Product changed: {relative}')
    env = os.environ.copy()
    env['CARGO_TARGET_DIR'] = str(args.target_dir.resolve() if args.target_dir else scratch / 'target')
    env['RUSTFLAGS'] = '-C instrument-coverage'
    env['CARGO_BUILD_JOBS'] = str(args.jobs)
    env.pop('CARGO_ENCODED_RUSTFLAGS', None)
    sysroot = Path(capture(['rustc', '--print', 'sysroot'], env=env))
    rust_version = capture(['rustc', '-vV'], env=env)
    host = next(line.split(': ', 1)[1] for line in rust_version.splitlines() if line.startswith('host:'))
    tool_dir = sysroot / 'lib/rustlib' / host / 'bin'
    cov, prof = tool_dir / 'llvm-cov', tool_dir / 'llvm-profdata'
    require(cov.is_file() and prof.is_file(), 'Install rustup component llvm-tools-preview first.')
    cargo_home = env.get('CARGO_HOME', str(Path.home() / '.cargo'))

    def sanitize(text):
        return (text.replace(env['CARGO_TARGET_DIR'], '<COVERAGE_TARGET_DIR>')
                .replace(str(scratch), '<COVERAGE_ROOT>')
                .replace(str(root), '<PROJECT_ROOT>')
                .replace(cargo_home, '<CARGO_HOME>'))

    def run(args_, log, run_env=env):
        print('Running:', ' '.join(sanitize(str(a)) for a in args_[:4]),
              f'({len(args_)} arguments)', flush=True)
        with (scratch / log).open('w') as stream:
            result = subprocess.run(args_, cwd=project, env=run_env,
                                    stdout=stream, stderr=subprocess.STDOUT)
        (output / log).write_text(sanitize((scratch / log).read_text()))
        return result.returncode

    results = {}
    for stage in ['before', 'after']:
        if stage == 'after':
            for relative in ADDED_TEST_FILES:
                # Preserve content, not mtime: an older mtime can make Cargo reuse baseline tests.
                shutil.copyfile(root / relative, project / relative)
                require(digest(root / relative) == digest(project / relative), 'Test overlay mismatch')
        stage_env = env.copy()
        stage_env['LLVM_PROFILE_FILE'] = str(scratch / f'{stage}-build' / '%m-%p.profraw')
        # JSON artifacts identify the exact test binaries instead of globbing stale targets.
        build = subprocess.run(
            ['cargo', 'test', '--locked', '--tests', '--no-run', '--message-format=json',
             '--jobs', str(args.jobs)], cwd=project, env=stage_env,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        (output / f'{stage}-build.log').write_text(sanitize(build.stderr))
        require(build.returncode == 0, f'{stage} instrumented build failed; see build log')
        artifacts = [json.loads(line) for line in build.stdout.splitlines() if line.startswith('{')]
        binaries = sorted({a['executable'] for a in artifacts
                           if a.get('reason') == 'compiler-artifact'
                           and a.get('profile', {}).get('test') and a.get('executable')})
        require(bool(binaries), 'No instrumented test binaries found')
        stage_env['LLVM_PROFILE_FILE'] = str(scratch / f'{stage}-raw' / '%m-%p.profraw')
        command = ['cargo', 'test', '--locked', '--tests', '--no-fail-fast', '--jobs', str(args.jobs)]
        if stage == 'after':
            # The four known faults are #[ignore]d so CI stays green; the measurement still runs them.
            command += ['--', '--include-ignored']
        status = run(command, f'{stage}-tests.log', stage_env)
        text = (scratch / f'{stage}-tests.log').read_text()
        counts = re.findall(r'test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;', text)
        require(bool(counts), f'{stage} has no test result summaries')
        totals = dict(zip(['passed', 'failed', 'ignored'],
                          map(sum, zip(*(map(int, row) for row in counts)))))
        failures = re.findall(r'^test (\S+) \.\.\. FAILED$', text, re.M)
        if stage == 'before':
            require(status == 0 and totals == {'passed': 206, 'failed': 0, 'ignored': 0},
                    'Baseline must run all 206 original tests successfully')
        else:
            require(totals == {'passed': 216, 'failed': 4, 'ignored': 0},
                    'Augmented run must execute all 220 tests, including the 14 additions')
            require(status == 101 and len(failures) == 4 and set(failures) == EXPECTED_FAILURES,
                    'Only the four known regression failures are expected')
        profiles = sorted((scratch / f'{stage}-raw').glob('*.profraw'))
        require(bool(profiles), f'{stage} generated no runtime profiles')
        profdata = scratch / f'{stage}.profdata'
        require(run([str(prof), 'merge', '--sparse', '--num-threads=2',
                     *map(str, profiles), '-o', str(profdata)], f'{stage}-merge.log') == 0,
                f'{stage} profile merge failed')
        common = [f'--instr-profile={profdata}', '--num-threads=2']
        objects = [f'--object={binary}' for binary in binaries]
        sources = [str(project / relative) for relative in SOURCES]
        exported = subprocess.run([str(cov), 'export', '--summary-only', *common,
                                   *objects, '--sources', *sources],
                                  cwd=project, capture_output=True, text=True)
        (output / f'{stage}-export.log').write_text(sanitize(exported.stderr))
        require(exported.returncode == 0, f'{stage} llvm-cov export failed')
        files = {}
        for part in json.loads(exported.stdout)['data']:
            for item in part['files']:
                relative = str(Path(item['filename']).relative_to(project))
                if relative in SOURCES:
                    files[relative] = item['summary']
        require(set(files) == set(SOURCES), f'Unexpected measured files: {sorted(files)}')
        metrics = {}
        for metric in ['lines', 'functions', 'regions']:
            count = sum(item[metric]['count'] for item in files.values())
            covered = sum(item[metric]['covered'] for item in files.values())
            metrics[metric] = {'count': count, 'covered': covered,
                               'percent': round(100 * covered / count, 4) if count else None}
        require(run([str(cov), 'report', *common, *objects, '--sources', *sources],
                    f'{stage}-coverage.txt') == 0, f'{stage} coverage report failed')
        require(run([str(cov), 'show', '--format=text', *common, *objects,
                     '--sources', *sources], f'{stage}-source-coverage.txt') == 0,
                f'{stage} annotated source report failed')
        results[stage] = {'test_command': ' '.join(command), 'test_exit_code': status,
                          'test_counts': totals, 'failed_tests': failures,
                          'test_binary_count': len(binaries), 'raw_profile_count': len(profiles),
                          'files': files, 'scope_totals': metrics}
        (output / f'{stage}-summary.json').write_text(json.dumps(results[stage], indent=2) + '\n')
        print(stage, totals, metrics, flush=True)
    require(all(results['before']['files'][name]['lines']['count'] ==
                results['after']['files'][name]['lines']['count'] for name in SOURCES),
            'Line denominators changed; investigate before comparing percentages')
    comparison = {
        'operator': 'AI', 'added_test_count': 14,
        'script_sha256': digest(Path(__file__).resolve()), 'baseline': BASELINE, 'product_source_changed': False,
        'scope': SOURCES, 'added_test_files': ADDED_TEST_FILES,
        'source_sha256': {name: digest(project / name) for name in SOURCES},
        'test_source_sha256': {name: digest(root / name) for name in ADDED_TEST_FILES},
        'rustc': rust_version, 'cargo': capture(['cargo', '--version'], env=env),
        'llvm_cov': capture([str(cov), '--version']),
        'test_scope': 'all unit and integration tests; no doctests, manual runs or real models',
        'metrics': 'line, function and region coverage of the fixed nine files; branch coverage not measured',
        'denominator_check': 'line counts identical for every scoped file',
        'before': results['before'], 'after': results['after'],
        'line_percentage_point_delta': round(results['after']['scope_totals']['lines']['percent']
                                             - results['before']['scope_totals']['lines']['percent'], 4),
        'limitations': [
            'Execution coverage does not establish correct behavior; four added tests fail.',
            'Function/region counts can differ due to test-induced generic instantiations.',
            'The nine-file scope is not the whole repository or every lifecycle dependency.',
            'Test fixtures use recording tmux stubs, not real models or real tmux lifecycles.',
        ],
        'method_source': 'https://doc.rust-lang.org/stable/rustc/instrument-coverage.html',
        'sanitization': 'temporary/project/Cargo home absolute paths replaced in shared logs',
    }
    (output / 'comparison.json').write_text(json.dumps(comparison, indent=2) + '\n')
    print('Coverage comparison saved:', output, flush=True)
    print('Raw profiles and build artifacts retained:', scratch, flush=True)


if __name__ == '__main__':
    main()
