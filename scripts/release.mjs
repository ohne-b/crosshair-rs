import { isDeepStrictEqual } from 'node:util';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import semver from 'semver';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const repository = 'ohne-b/crosshair-rs';
const url = `https://github.com/${repository}`;
const run = (command, args, options = {}) => execFileSync(command, args, { cwd: root, encoding: 'utf8', ...options }).trim();
const json = path => JSON.parse(readFileSync(path, 'utf8'));
const writeJson = (path, value) => writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
const setupFilename = version => `crosshair-rs-${version}-windows-x64-setup.exe`;
const linuxPackages = { 'linux-x86_64-appimage': 'AppImage', 'linux-x86_64-deb': 'deb' };
const linuxFilename = (version, extension) => `crosshair-rs-${version}-linux-x64.${extension}`;
const releaseFiles = version => [setupFilename(version), 'latest.json', 'latest-v2.json',
  ...Object.values(linuxPackages).map(extension => linuxFilename(version, extension))];
export const digest = bytes => createHash('sha256').update(bytes).digest('hex');

export function releaseVersion(value, previous) {
  if (typeof value !== 'string' || value.length > 128 || semver.valid(value) !== value || semver.parse(value).build.length ||
      (previous && !semver.gt(value, previous)) ||
      (semver.prerelease(value) && !/^(alpha|beta|rc)\.(0|[1-9]\d{0,4})$/.test(semver.parse(value).prerelease.join('.'))) ||
      (semver.prerelease(value) && semver.prerelease(value)[1] >= 20000) ||
      [semver.major(value), semver.minor(value), semver.patch(value)].some(part => part > 65535)) {
    throw new Error('Use MAJOR.MINOR.PATCH or -alpha.N/-beta.N/-rc.N (N below 20000), within MSIX limits and greater than the previous version.');
  }
  return value;
}

export function packageVersion(value) {
  releaseVersion(value);
  const parsed = semver.parse(value);
  const revision = parsed.prerelease.length ? { alpha: 0, beta: 20000, rc: 40000 }[parsed.prerelease[0]] + parsed.prerelease[1] : 65535;
  return `${parsed.major}.${parsed.minor}.${parsed.patch}.${revision}`;
}

export function releaseNotes(notes) {
  const text = notes.replaceAll('\r\n', '\n').trim();
  if (!text.startsWith('- ') || text.length > 16000 || /^(?:- |  )?(?:Changelog:\s|Please \[open an issue\]\()/im.test(text) ||
      text.split('\n').some(line => line && !/^(?:- |  )/.test(line))) {
    throw new Error('Release notes must contain concise Markdown bullets, without headings or generated footers.');
  }
  return text;
}

export function releaseBody(notes, version, previous = null) {
  releaseVersion(version, previous && releaseVersion(previous));
  const changes = previous ? `compare/v${previous}...v${version}` : `commits/v${version}`;
  return `${releaseNotes(notes)}\n\nChangelog: ${url}/${changes}\n\nPlease [open an issue](${url}/issues/new) to report bugs or request features.\n`;
}

export function validateBuild(build, version, commit, publicKey, publisher) {
  releaseVersion(version);
  if (build.schemaVersion !== 3 || build.version !== version || build.packageVersion !== packageVersion(version) ||
      build.commit !== commit || build.dirty !== false || build.platform !== 'windows-x86_64-nsis' ||
      build.signed !== false || build.releaseCandidate !== true || !/^[a-f0-9]{64}$/.test(build.sha256) ||
      build.package !== `crosshair-rs-${version}-windows-x64-gamebar.unsigned.msix` ||
      build.setup !== setupFilename(version) || !/^[a-f0-9]{64}$/.test(build.setupSha256) ||
      !/^[a-f0-9]{64}$/.test(build.gamebarSha256) ||
      build.configuration?.updatesConfigured !== true || build.configuration.version !== version ||
      build.configuration.packageName !== 'OhneB.crosshair-rs' || !publicKey || !publisher ||
      build.configuration.updatePublicKey !== publicKey || build.configuration.packagePublisher !== publisher) {
    throw new Error('Build provenance, product version or compiled update trust differs from the requested release.');
  }
}

function latestValidation(candidates, main) {
  return candidates.filter(run => run.head_sha === main && run.head_branch === 'main' &&
    ['push', 'workflow_dispatch'].includes(run.event)).sort((a, b) => b.run_number - a.run_number)[0];
}

export function validateRun(selected, candidates, main, attempt, expectedArtifact) {
  if (selected.repository?.full_name !== repository || selected.head_repository?.full_name !== repository ||
      selected.head_branch !== 'main' || selected.head_sha !== main || !['push', 'workflow_dispatch'].includes(selected.event) ||
      selected.status !== 'completed' || selected.conclusion !== 'success' || selected.path !== '.github/workflows/validation.yml') {
    throw new Error('Publication requires successful Validation on exact canonical main.');
  }
  const latest = latestValidation(candidates, main);
  if (!latest || latest.id !== selected.id || latest.run_attempt !== selected.run_attempt || latest.conclusion !== 'success') {
    throw new Error('A newer validation run or attempt supersedes this artifact. Revalidate main.');
  }
  const { jobs, total_count } = attempt;
  if (jobs.length !== total_count) throw new Error('Incomplete job list for the selected Validation attempt.');
  for (const name of ['Rust and source checks', 'Linux checks, AppImage and Debian package', 'Windows setup and deployment']) {
    const matches = jobs.filter(job => job.name === name);
    const job = matches[0];
    if (matches.length !== 1 || job.run_id !== selected.id || job.run_attempt !== selected.run_attempt ||
        job.head_sha !== main || job.status !== 'completed' || job.conclusion !== 'success') {
      throw new Error(`Validation needs a successful "${name}" in the same attempt. Rerun all jobs.`);
    }
  }
  const artifact = `windows-${main}-${selected.id}-${selected.run_attempt}`;
  if (expectedArtifact && artifact !== expectedArtifact) throw new Error('The validated artifact was superseded during publication.');
  return artifact;
}

function signedArtifact(version, signature, domain, name) {
  if (typeof signature !== 'string') throw new Error('Package signature is required.');
  const lines = signature.trimEnd().split(/\r?\n/);
  if (signature.length > 3072 || lines.length !== 4 || lines[2] !== `trusted comment: ${domain}:${version}` ||
      !lines[0].startsWith('untrusted comment: ') || Buffer.from(lines[1], 'base64').length !== 74 ||
      Buffer.from(lines[3], 'base64').length !== 64 || Buffer.from(lines[1], 'base64').subarray(0, 2).toString() !== 'ED') {
    throw new Error('Expected a prehashed Minisign signature authenticating this installer and version.');
  }
  return { url: `${url}/releases/download/v${version}/${name}`, signature: Buffer.from(signature).toString('base64') };
}

function header(version, date) {
  releaseVersion(version);
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/.test(date) || !Number.isFinite(Date.parse(date)) ||
      new Date(date).toISOString().replace('.000Z', 'Z') !== date) throw new Error('Invalid publication date.');
  return { schemaVersion: 2, version, notes: `[Check release notes on GitHub](${url}/releases/tag/v${version})`, pub_date: date };
}

export function manifest(version, signature, date) {
  return { ...header(version, date), platforms: {
    'windows-x86_64-nsis': signedArtifact(version, signature, 'desktop', setupFilename(version)) } };
}

function unifiedManifest(windows, signatures) {
  const linux = Object.fromEntries(Object.entries(linuxPackages).map(([domain, extension]) =>
    [domain, signedArtifact(windows.version, signatures[domain], domain, linuxFilename(windows.version, extension))]));
  return { ...windows, platforms: { ...windows.platforms, ...linux } };
}

function linuxBuild(directory, configuration) {
  const value = releaseVersion(version());
  const config = json(configuration);
  const releaseCandidate = process.env.CROSSHAIR_LINUX_CHANNEL === 'release';
  if (config.updatesConfigured !== releaseCandidate || config.version !== value ||
      config.packageName !== 'crosshair-rs' || (releaseCandidate && config.updatePublicKey !== process.env.CROSSHAIR_UPDATE_PUBLIC_KEY)) {
    throw new Error('Linux binaries differ from the requested configuration.');
  }
  const files = Object.fromEntries(Object.values(linuxPackages).map(extension => {
    const name = linuxFilename(value, extension);
    return [name, digest(readFileSync(join(directory, name)))];
  }));
  writeJson(join(directory, 'linux.json'), { schemaVersion: 1, version: value, platform: 'linux-x86_64',
    commit: run('git', ['rev-parse', 'HEAD']), dirty: Boolean(run('git', ['status', '--porcelain'])),
    releaseCandidate, configuration: config, files });
}

export function validateLinuxBuild(directory, version, commit, publicKey) {
  const build = json(join(directory, 'linux.json'));
  const config = build.configuration;
  if (build.schemaVersion !== 1 || build.version !== releaseVersion(version) || build.commit !== commit ||
      build.dirty !== false || build.platform !== 'linux-x86_64' || build.releaseCandidate !== true ||
      config?.updatesConfigured !== true || !publicKey || config.updatePublicKey !== publicKey ||
      config.version !== version || config.packageName !== 'crosshair-rs') {
    throw new Error('Invalid Linux build provenance or compiled update key.');
  }
  for (const extension of Object.values(linuxPackages)) {
    const name = linuxFilename(version, extension);
    const bytes = readFileSync(join(directory, name));
    if (!bytes.length || bytes.length > 512 * 1024 * 1024 || digest(bytes) !== build.files?.[name]) {
      throw new Error('Missing or changed Linux package.');
    }
  }
}

function version() {
  const metadata = JSON.parse(run('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1']));
  const versions = new Set(metadata.packages.filter(value => metadata.workspace_members.includes(value.id)).map(value => value.version));
  if (versions.size !== 1) throw new Error('All workspace packages must inherit the product version.');
  return [...versions][0];
}

function prepare(next) {
  const current = version();
  releaseVersion(next, current);
  const path = join(root, 'Cargo.toml');
  const source = readFileSync(path, 'utf8');
  const changed = source.replace(/(\[workspace\.package\][\s\S]*?^version\s*=\s*")[^"]+("\s*$)/m,
    (_match, before, after) => `${before}${next}${after}`);
  if (source === changed) throw new Error('Workspace version was not updated.');
  const lock = readFileSync(join(root, 'Cargo.lock'));
  try {
    writeFileSync(path, changed);
    run('cargo', ['update', '--workspace', '--offline']);
    if (version() !== next) throw new Error('Workspace version synchronization failed.');
  } catch (error) { writeFileSync(path, source); writeFileSync(join(root, 'Cargo.lock'), lock); throw error; }
}

export function notesFor(value, content = readFileSync(join(root, 'CHANGELOG.md'), 'utf8')) {
  releaseVersion(value);
  const sections = content.split(/^##[ \t]+/m).slice(1).map(section => {
    const [heading, ...lines] = section.split(/\r?\n/);
    const version = heading.match(/^(?:\[v?([^\]]+)\]|v?(\S+))/);
    return { tag: version?.[1] ?? version?.[2], notes: lines.join('\n') };
  });
  const index = sections.findIndex(section => section.tag === value);
  const following = sections.slice(index + 1);
  if (index < 0 || following.some(section => section.tag === value)) throw new Error('Exactly one changelog entry is required.');
  const includePrereleases = Boolean(semver.prerelease(value));
  const previous = following.map(section => section.tag)
    .find(tag => semver.valid(tag) && (includePrereleases || !semver.prerelease(tag)));
  return releaseBody(sections[index].notes, value, previous);
}

function api(path) { return JSON.parse(run('gh', ['api', path])); }

function gate(requested, expectedArtifact, phase) {
  releaseVersion(requested);
  if (version() !== requested) throw new Error('Release differs from the workspace version.');
  notesFor(requested);
  const main = api(`repos/${repository}/commits/main`).sha;
  if (run('git', ['rev-parse', 'HEAD']) !== main || process.env.GITHUB_REF !== 'refs/heads/main') throw new Error('Run this workflow from current canonical main.');
  const candidates = api(`repos/${repository}/actions/workflows/validation.yml/runs?branch=main&head_sha=${main}&per_page=100`).workflow_runs;
  const latest = latestValidation(candidates, main);
  if (!latest) throw new Error('Exact-main validation is missing.');
  const id = latest.id;
  const selected = api(`repos/${repository}/actions/runs/${id}`);
  const attempt = api(`repos/${repository}/actions/runs/${id}/attempts/${selected.run_attempt}/jobs?per_page=100`);
  const artifact = validateRun(selected, candidates, main, attempt, expectedArtifact);
  const linuxArtifact = `linux-${main}-${selected.id}-${selected.run_attempt}`;
  const artifacts = api(`repos/${repository}/actions/runs/${id}/artifacts?per_page=100`).artifacts;
  for (const name of [artifact, linuxArtifact]) {
    if (artifacts.filter(value => value.name === name && !value.expired).length !== 1) {
      throw new Error('A validated immutable artifact is missing or expired. Revalidate.');
    }
  }
  const releases = api(`repos/${repository}/releases?per_page=100`).filter(value => value.tag_name === `v${requested}`);
  const tags = api(`repos/${repository}/git/matching-refs/tags/v${requested}`).filter(value => value.ref === `refs/tags/v${requested}`);
  if (phase === 'draft') {
    if (!expectedArtifact || releases.length !== 1 || !releases[0].draft || releases[0].target_commitish !== main ||
        releases[0].author?.login !== 'ohne-b' || tags.some(tag => tag.object.type !== 'commit' || tag.object.sha !== main)) {
      throw new Error('The verified owner-authored draft no longer targets the validated revision.');
    }
  } else if (phase || releases.length || tags.length) {
    throw new Error('Release or tag already exists, or the publication phase is invalid.');
  }
  writeFileSync(process.env.GITHUB_OUTPUT, `artifact=${artifact}\nlinux_artifact=${linuxArtifact}\ncommit=${main}\nrun=${id}\nprerelease=${semver.prerelease(requested) !== null}\n`, { flag: 'a' });
}

export function metadata(directory, value, setupSignature, signatureDirectory) {
  releaseVersion(value);
  const date = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z');
  // Older Windows clients reject additional platforms in latest.json.
  const windows = manifest(value, readFileSync(setupSignature, 'utf8'), date);
  writeJson(join(directory, 'latest.json'), windows);
  const signatures = Object.fromEntries(Object.keys(linuxPackages).map(domain =>
    [domain, readFileSync(join(signatureDirectory, `${domain}.minisig`), 'utf8')]));
  writeJson(join(directory, 'latest-v2.json'), unifiedManifest(windows, signatures));
  const files = releaseFiles(value);
  writeFileSync(join(directory, 'SHA256SUMS'), files.map(name => `${digest(readFileSync(join(directory, name)))}  ${name}\n`).join(''));
}

export function verifyAssets(directory, value) {
  releaseVersion(value);
  const expected = releaseFiles(value).sort();
  const lines = readFileSync(join(directory, 'SHA256SUMS'), 'utf8').trimEnd().split('\n');
  const names = [];
  for (const line of lines) {
    const match = /^([a-f0-9]{64})  ([a-zA-Z0-9._-]+)$/.exec(line);
    if (!match || !expected.includes(match[2]) || names.includes(match[2]) || digest(readFileSync(join(directory, match[2]))) !== match[1]) throw new Error('Release checksum verification failed.');
    names.push(match[2]);
  }
  if (!isDeepStrictEqual(names.sort(), expected) ||
      !isDeepStrictEqual(readdirSync(directory).sort(), [...expected, 'SHA256SUMS'].sort())) throw new Error('Unexpected or missing release assets.');
  const actual = json(join(directory, 'latest.json'));
  const artifact = actual.platforms?.['windows-x86_64-nsis'];
  const generated = manifest(value, Buffer.from(artifact.signature, 'base64').toString('utf8'), actual.pub_date);
  if (!isDeepStrictEqual(actual, generated)) throw new Error('Updater metadata does not match the signed release.');
  const unified = json(join(directory, 'latest-v2.json'));
  const signatures = Object.fromEntries(Object.keys(linuxPackages).map(domain =>
    [domain, Buffer.from(unified.platforms[domain].signature, 'base64').toString('utf8')]));
  if (!isDeepStrictEqual(unified, unifiedManifest(generated, signatures))) {
    throw new Error('Unified updater metadata does not match the signed release.');
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, ...args] = process.argv.slice(2);
  try {
    switch (command) {
      case 'version': console.log(version()); break;
      case 'bump': prepare(...args); break;
      case 'package-version': console.log(packageVersion(args[0])); break;
      case 'gate': gate(...args); break;
      case 'body': writeFileSync(args[1], notesFor(args[0])); break;
      case 'metadata': metadata(...args); break;
      case 'verify-assets': verifyAssets(...args); break;
      case 'linux-build': linuxBuild(...args); break;
      case 'verify-build': {
        const [directory, requested, commit] = args;
        const build = json(join(directory, 'build.json'));
        validateBuild(build, requested, commit, process.env.CROSSHAIR_UPDATE_PUBLIC_KEY, process.env.CROSSHAIR_PACKAGE_PUBLISHER);
        validateLinuxBuild(join(directory, 'linux'), requested, commit, process.env.CROSSHAIR_UPDATE_PUBLIC_KEY);
        if (digest(readFileSync(join(directory, build.package))) !== build.sha256 ||
            digest(readFileSync(join(directory, build.setup))) !== build.setupSha256) throw new Error('Immutable package or setup hash mismatch.');
        break;
      }
      default: throw new Error('Unknown release command.');
    }
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
