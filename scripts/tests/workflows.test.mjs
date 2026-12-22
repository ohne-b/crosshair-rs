import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { matchesGlob } from 'node:path/posix';
import { parse } from 'yaml';
import { validateWorkflow } from '../validate-workflows.mjs';

const workflow = name => parse(readFileSync(new URL(`../../.github/workflows/${name}.yml`, import.meta.url), 'utf8'));

function runsFor(filter, files) {
  if (filter['paths-ignore']) {
    return files.some(file => !filter['paths-ignore'].some(pattern => matchesGlob(file, pattern)));
  }
  return files.some(file => filter.paths.reduce((included, pattern) => {
    const exclude = pattern.startsWith('!');
    return matchesGlob(file, exclude ? pattern.slice(1) : pattern) ? !exclude : included;
  }, false));
}

test('website and Markdown changes avoid application CI without skipping mixed application changes', () => {
  const application = workflow('validation');
  const website = workflow('website-validation');
  const cases = [
    [['website/src/components/Hero.astro'], false, true],
    [['website/package-lock.json'], false, true],
    [['website/public/assets/logo.svg'], false, true],
    [['assets/icons/brand-discord.svg'], true, true],
    [['README.md', 'docs/architecture.md', 'AGENTS.md'], false, false],
    [['website/README.md'], false, false],
    [['website/src/styles/global.css', 'docs/usage.md'], false, true],
    [['.github/workflows/website-validation.yml'], false, true],
    [['crates/core/src/lib.rs', 'docs/architecture.md'], true, true],
    [['apps/editor/src/app.rs'], true, true],
    [['apps/engine/src/commands.rs'], true, true],
    [['apps/engine/src/runtime.rs'], true, false],
    [['apps/engine/src/main.rs', 'website/src/pages/index.astro'], true, true],
    [['Cargo.lock'], true, false],
    [['scripts/release.mjs'], true, false],
    [['.github/workflows/validation.yml'], true, false],
  ];
  for (const event of ['pull_request', 'push']) {
    for (const [files, appRuns, websiteRuns] of cases) {
      assert.equal(runsFor(application.on[event], files), appRuns, `${event} application: ${files}`);
      assert.equal(runsFor(website.on[event], files), websiteRuns, `${event} website: ${files}`);
    }
  }
});

test('deployment and release workflows stay manual while validation remains manually available', () => {
  for (const name of ['deploy-website', 'prepare-release', 'publish-release']) {
    assert.deepEqual(Object.keys(workflow(name).on), ['workflow_dispatch']);
  }
  for (const name of ['validation', 'website-validation']) {
    assert.ok(Object.hasOwn(workflow(name).on, 'workflow_dispatch'));
    assert.deepEqual(workflow(name).on.push.branches, ['main']);
  }
});

test('automatic checks can use pinned nested actions and either supported shell', () => {
  const action = { uses: `owner/repo/actions/build@${'a'.repeat(40)}` };
  const job = { 'runs-on': 'ubuntu-latest', steps: [action, { run: 'true', shell: 'bash' }] };
  const check = () => validateWorkflow('lint.yml', {
    on: ['push'], permissions: { contents: 'read' }, jobs: { lint: job },
  });
  assert.equal(check().get('lint.yml-lint-1.sh'), 'true');
  job.steps[1].shell = 'pwsh';
  assert.equal(check().get('lint.yml-lint-1.ps1'), 'true');
  job.environment = 'prod';
  assert.throws(check, /manually dispatched/);
  delete job.environment;
  action.uses = 'owner/repo/actions/build@main';
  assert.throws(check, /pin action/);
});
