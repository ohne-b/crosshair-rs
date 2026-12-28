import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { parse } from 'yaml';
import { releaseVersion, packageVersion, releaseNotes, releaseBody, notesFor, validateBuild, validateRun, manifest, metadata, verifyAssets, validateLinuxBuild, digest } from '../release.mjs';

test('release versions preserve SemVer order in unsigned MSIX package versions', () => {
  const versions = ['0.1.0-alpha.0', '0.1.0-alpha.1', '0.1.0-alpha.19999', '0.1.0-beta.0', '0.1.0-beta.19999', '0.1.0-rc.0', '0.1.0-rc.19999', '0.1.0', '0.1.1-alpha.0'];
  let previous = null;
  let mapped = null;
  for (const version of versions) {
    assert.equal(releaseVersion(version, previous), version);
    const next = packageVersion(version).split('.').reduce((value, part) => (value << 16n) | BigInt(part), 0n);
    if (mapped !== null) assert.ok(next > mapped);
    previous = version; mapped = next;
  }
  assert.equal(packageVersion('0.1.0-alpha.1'), '0.1.0.1');
  assert.equal(packageVersion('0.1.0'), '0.1.0.65535');
  for (const value of ['v1.2.3', '01.2.3', '1.2.3-preview.1', '1.2.3-alpha.20000', '1.2.3-rc.01', '1.2.3+build', '65536.0.0', '1.2']) assert.throws(() => releaseVersion(value));
  assert.throws(() => releaseVersion('0.1.0-alpha.1', '0.1.0'));
});
test('notes have a single generated comparison and issue footer', () => {
  assert.equal(releaseNotes('- Fixed a bug.\r\n- Improved rendering.'), '- Fixed a bug.\n- Improved rendering.');
  for (const value of ['', '# Changes', 'Changelog: link', '- Changelog: duplicate', '- Fixed.\nReport an issue']) assert.throws(() => releaseNotes(value));
  const note = '- fix: Repair the Open an issue button and Report issue link.';
  assert.equal(releaseNotes(note), note);
  const section = '## v1.2.3\n\n' + note + '\n';
  assert.ok(notesFor('1.2.3', section).startsWith(note));
  assert.throws(() => notesFor('1.2.3', section.repeat(2)));
  const body = releaseBody('- Fixed.', '1.2.3', '1.2.2');
  assert.equal(body.match(/Changelog:/g).length, 1);
  assert.equal(body.match(/open an issue/g).length, 1);
  assert.ok(body.endsWith('Please [open an issue](https://github.com/ohne-b/crosshair-rs/issues/new) to report bugs or request features.\n'));
  const first = notesFor('0.1.0-alpha.1', '# Changelog\n\n## [v0.1.0-alpha.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.1) 2026-11-12\n\n- First alpha.\n');
  assert.ok(first.includes('Changelog: https://github.com/ohne-b/crosshair-rs/commits/v0.1.0-alpha.1'));
});
test('stable notes compare stable releases and prerelease notes compare adjacent releases', () => {
  const history = ['0.2.0', '0.2.0-rc.2', '0.2.0-rc.1', '0.1.0', '0.1.0-beta.1']
    .map(version => `## [v${version}](https://github.com/ohne-b/crosshair-rs/releases/tag/v${version}) 2026-11-21\n\n- Fixed.\n`)
    .join('\n');
  const footer = version => notesFor(version, history).split('\n').find(line => line.startsWith('Changelog:'));
  const repo = 'Changelog: https://github.com/ohne-b/crosshair-rs';
  assert.equal(footer('0.2.0'), `${repo}/compare/v0.1.0...v0.2.0`);
  assert.equal(footer('0.2.0-rc.2'), `${repo}/compare/v0.2.0-rc.1...v0.2.0-rc.2`);
  assert.equal(footer('0.2.0-rc.1'), `${repo}/compare/v0.1.0...v0.2.0-rc.1`);
  assert.equal(footer('0.1.0'), `${repo}/commits/v0.1.0`);
});
test('artifact promotion binds clean source, compiled trust and package hash', () => {
  const build = { schemaVersion: 3, version: '1.2.3', packageVersion: '1.2.3.65535', commit: 'a'.repeat(40), dirty: false,
    platform: 'windows-x86_64-nsis', signed: false, releaseCandidate: true, sha256: 'b'.repeat(64),
    setup: 'crosshair-rs-1.2.3-windows-x64-setup.exe', setupSha256: 'c'.repeat(64),
    gamebarSha256: 'd'.repeat(64),
    package: 'crosshair-rs-1.2.3-windows-x64-gamebar.unsigned.msix', configuration: { version: '1.2.3', packageName: 'OhneB.crosshair-rs',
      updatesConfigured: true, updatePublicKey: 'fixture', packagePublisher: 'CN=fixture' } };
  const validate = value => validateBuild(value, '1.2.3', 'a'.repeat(40), 'fixture', 'CN=fixture');
  validate(build);
  for (const patch of [{ dirty: true }, { signed: true }, { commit: 'c'.repeat(40) }, { releaseCandidate: false }, { sha256: 'wrong' },
    { configuration: { ...build.configuration, updatePublicKey: 'wrong' } }, { package: '../elsewhere.msix' },
    { setup: '../elsewhere.exe' }, { setupSha256: 'wrong' }, { gamebarSha256: 'wrong' }]) assert.throws(() => validate({ ...build, ...patch }));
});
const run = { id: 42, run_number: 5, run_attempt: 1, repository: { full_name: 'ohne-b/crosshair-rs' },
  head_repository: { full_name: 'ohne-b/crosshair-rs' }, head_branch: 'main', head_sha: 'a'.repeat(40),
  event: 'push', status: 'completed', conclusion: 'success', path: '.github/workflows/validation.yml' };
const workflow = parse(readFileSync(new URL('../../.github/workflows/validation.yml', import.meta.url), 'utf8'));
function attempt(selected) {
  const jobs = Object.values(workflow.jobs).map(({ name }) => ({ name, run_id: selected.id, run_attempt: selected.run_attempt,
    head_sha: selected.head_sha, status: 'completed', conclusion: 'success' }));
  return { jobs, total_count: jobs.length };
}
test('publication requires all validation jobs to succeed in the same attempt', () => {
  const retry = { ...run, run_attempt: 2 };
  const results = attempt(retry).jobs;
  const check = (jobs, total_count = jobs.length) => validateRun(retry, [retry], run.head_sha, { jobs, total_count });
  for (const result of results) {
    assert.throws(() => check(results.filter(job => job !== result)), /attempt/);
    assert.throws(() => check([...results, result]), /attempt/);
  }
  for (const patch of [{ run_attempt: 1 }, { run_id: 43 }, { head_sha: 'b'.repeat(40) }, { status: 'in_progress' },
    { conclusion: 'skipped' }, { conclusion: 'failure' }]) {
    assert.throws(() => check(results.map(job => job.name === workflow.jobs.checks.name ? { ...job, ...patch } : job)), /attempt/);
  }
  assert.throws(() => check(results, results.length + 1), /attempt/);
  assert.equal(check(results), `windows-${run.head_sha}-42-2`);
});
test('only latest successful canonical-main validation can be promoted', () => {
  const validate = (selected, candidates, artifact) => validateRun(selected, candidates, run.head_sha, attempt(selected), artifact);
  const artifact = `windows-${run.head_sha}-42-1`;
  assert.equal(validate(run, [run]), artifact);
  const newer = { ...run, id: 43, run_number: 6 };
  for (const patch of [{ head_sha: 'b'.repeat(40) }, { head_branch: 'feature' }, { event: 'pull_request' }]) {
    assert.equal(validate(run, [{ ...newer, ...patch }, run]), artifact);
  }
  for (const patch of [{ head_branch: 'feature' }, { event: 'pull_request' }, { conclusion: 'cancelled' },
    { path: '.github/workflows/other.yml' }, { head_repository: { full_name: 'attacker/crosshair-rs' } }]) assert.throws(() => validate({ ...run, ...patch }, [run]));
  assert.throws(() => validate(run, [{ ...run, id: 43, run_number: 6, conclusion: 'failure' }, run]));
  assert.throws(() => validate(run, [{ ...run, run_attempt: 3, conclusion: 'cancelled' }]));
  const retry = { ...run, run_attempt: 3 };
  assert.throws(() => validate(retry, [retry], artifact));
  assert.equal(validate(retry, [retry], `windows-${run.head_sha}-42-3`), `windows-${run.head_sha}-42-3`);
});
test('latest manifest rejects wrong signed version and legacy signatures', () => {
  const data = Buffer.alloc(74); data.write('ED');
  const signature = `untrusted comment: fixture\n${data.toString('base64')}\ntrusted comment: desktop:1.2.3\n${Buffer.alloc(64).toString('base64')}\n`;
  const result = manifest('1.2.3', signature, '2026-11-11T12:00:00Z');
  // The v0.9.0 reader rejects extra fields at every level of this document.
  assert.deepEqual(result, {
    schemaVersion: 2,
    version: '1.2.3',
    notes: '[Check release notes on GitHub](https://github.com/ohne-b/crosshair-rs/releases/tag/v1.2.3)',
    pub_date: '2026-11-11T12:00:00Z',
    platforms: {
      'windows-x86_64-nsis': {
        url: 'https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3/crosshair-rs-1.2.3-windows-x64-setup.exe',
        signature: Buffer.from(signature).toString('base64'),
      },
    },
  });
  assert.throws(() => manifest('1.2.3', undefined, result.pub_date));
  assert.throws(() => manifest('1.2.4', signature, result.pub_date));
  assert.throws(() => manifest('1.2.3', signature, '2026-02-31T12:00:00Z'));
  assert.throws(() => manifest('1.2.3', signature.replace('desktop:', 'gamebar:'), result.pub_date));
  data.write('Ed');
  assert.throws(() => manifest('1.2.3', signature.replace(signature.split('\n')[1], data.toString('base64')), result.pub_date));
});

test('release asset verification rejects changed installers, missing files and extra files', () => {
  const root = mkdtempSync(join(tmpdir(), 'crosshair-release-'));
  const directory = join(root, 'assets');
  mkdirSync(directory);
  try {
    const version = '0.1.0-alpha.1';
    const filename = `crosshair-rs-${version}-windows-x64-setup.exe`;
    const data = Buffer.alloc(74); data.write('ED');
    const signature = `untrusted comment: fixture\n${data.toString('base64')}\ntrusted comment: desktop:${version}\n${Buffer.alloc(64).toString('base64')}\n`;
    writeFileSync(join(directory, filename), 'fixture');
    const signatureFile = join(root, 'private.minisig');
    writeFileSync(signatureFile, signature);
    const signatures = {};
    for (const [platform, extension] of [['appimage', 'AppImage'], ['deb', 'deb']]) {
      const domain = `linux-x86_64-${platform}`;
      signatures[domain] = signature.replace('desktop:', `${domain}:`);
      writeFileSync(join(root, `${domain}.minisig`), signatures[domain]);
      writeFileSync(join(directory, `crosshair-rs-${version}-linux-x64.${extension}`), extension);
    }
    const debSignature = join(root, 'linux-x86_64-deb.minisig');
    writeFileSync(debSignature, signatures['linux-x86_64-appimage']);
    assert.throws(() => metadata(directory, version, signatureFile, root));
    writeFileSync(debSignature, signatures['linux-x86_64-deb']);
    metadata(directory, version, signatureFile, root);
    verifyAssets(directory, version);
    const legacy = JSON.parse(readFileSync(join(directory, 'latest.json')));
    const unified = JSON.parse(readFileSync(join(directory, 'latest-v2.json')));
    assert.deepEqual(legacy, manifest(version, signature, unified.pub_date));
    assert.deepEqual(Object.keys(unified.platforms).sort(), ['linux-x86_64-appimage', 'linux-x86_64-deb', 'windows-x86_64-nsis']);
    assert.deepEqual(unified.platforms['windows-x86_64-nsis'], legacy.platforms['windows-x86_64-nsis']);
    // Even a matching checksum must not let the two Windows offers diverge.
    const unifiedPath = join(directory, 'latest-v2.json');
    const sumsPath = join(directory, 'SHA256SUMS');
    const originalUnified = readFileSync(unifiedPath);
    const sums = readFileSync(sumsPath, 'utf8');
    const reordered = JSON.stringify(Object.fromEntries(Object.entries(unified).reverse()));
    writeFileSync(unifiedPath, reordered);
    writeFileSync(sumsPath, sums.replace(digest(originalUnified), digest(reordered)));
    verifyAssets(directory, version);
    unified.platforms['windows-x86_64-nsis'].url += '?other';
    const changed = JSON.stringify(unified);
    writeFileSync(unifiedPath, changed);
    writeFileSync(sumsPath, sums.replace(digest(originalUnified), digest(changed)));
    assert.throws(() => verifyAssets(directory, version), /Unified updater metadata/);
    writeFileSync(unifiedPath, originalUnified);
    writeFileSync(sumsPath, sums);
    const deb = join(directory, `crosshair-rs-${version}-linux-x64.deb`);
    writeFileSync(deb, 'changed');
    assert.throws(() => verifyAssets(directory, version));
    writeFileSync(deb, 'deb');
    verifyAssets(directory, version);
    writeFileSync(join(directory, filename), 'changed');
    assert.throws(() => verifyAssets(directory, version));
    writeFileSync(join(directory, filename), 'fixture');
    const manifestPath = join(directory, 'latest.json');
    const original = readFileSync(manifestPath);
    writeFileSync(manifestPath, original.toString().replace('0.1.0-alpha.1', '0.1.0-alpha.2'));
    assert.throws(() => verifyAssets(directory, version));
    writeFileSync(manifestPath, original);
    for (const extra of [filename.replace('-setup.exe', '-gamebar.exe'), 'minisign.exe', 'Install.ps1', 'package.msix', `${filename}.minisig`, 'Microsoft.VCLibs.x64.14.00.appx', 'Minisign-LICENSE.txt']) {
      writeFileSync(join(directory, extra), 'extra');
      assert.throws(() => verifyAssets(directory, version));
      rmSync(join(directory, extra));
    }
    rmSync(join(directory, filename));
    assert.throws(() => verifyAssets(directory, version));
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test('Linux release binds both payloads to the same clean build and compiled key', () => {
  const directory = mkdtempSync(join(tmpdir(), 'crosshair-linux-'));
  try {
    const version = '1.2.3-rc.2';
    const commit = 'a'.repeat(40);
    const files = {};
    for (const ext of ['AppImage', 'deb']) {
      const name = `crosshair-rs-${version}-linux-x64.${ext}`;
      writeFileSync(join(directory, name), ext);
      files[name] = digest(ext);
    }
    const build = { schemaVersion: 1, version, commit, dirty: false, platform: 'linux-x86_64', releaseCandidate: true,
      configuration: { updatesConfigured: true, updatePublicKey: 'fixture', version, packageName: 'crosshair-rs' }, files };
    const check = changes => {
      writeFileSync(join(directory, 'linux.json'), JSON.stringify({ ...build, ...changes }));
      validateLinuxBuild(directory, version, commit, 'fixture');
    };
    check({});
    for (const change of [{ dirty: true }, { commit: 'bad' }, { files: {} }, { releaseCandidate: false },
      { configuration: { ...build.configuration, updatePublicKey: 'other' } }]) assert.throws(() => check(change));
    writeFileSync(join(directory, `crosshair-rs-${version}-linux-x64.AppImage`), 'changed');
    assert.throws(() => check({}));
  } finally { rmSync(directory, { recursive: true, force: true }); }
});
