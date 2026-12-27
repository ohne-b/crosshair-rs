import { readFileSync, readdirSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseDocument } from 'yaml';

const directory = join(dirname(fileURLToPath(import.meta.url)), '../.github/workflows');
const snippets = join(directory, '../../target/workflow-scripts');
export function validateWorkflow(name, workflow) {
  const scripts = new Map();
  if (!workflow.on || !workflow.jobs || !workflow.permissions) throw new Error(`${name}: missing triggers, jobs or explicit permissions`);
  const triggers = typeof workflow.on === 'string' ? [workflow.on] : Array.isArray(workflow.on) ? workflow.on : Object.keys(workflow.on);
  const publishes = Object.values(workflow.jobs).some(job => (job.environment?.name ?? job.environment) === 'prod' || job.permissions?.pages === 'write');
  if (publishes && triggers.some(event => event !== 'workflow_dispatch')) throw new Error(`${name}: publishing must be manually dispatched`);
  for (const [jobName, job] of Object.entries(workflow.jobs)) {
    for (const [index, step] of (job.steps ?? []).entries()) {
      if (step.uses && !/^[\w-]+\/[\w.-]+(?:\/[\w.-]+)*@[a-f0-9]{40}$/.test(step.uses)) throw new Error(`${name}: pin action revisions`);
      if (step.run && /\$\{\{\s*(?:inputs\.|github\.event\.)/.test(step.run)) throw new Error(`${name}: pass user input through environment variables, not shell source`);
      if (step.run) {
        const shell = step.shell ?? job.defaults?.run?.shell ?? workflow.defaults?.run?.shell;
        if (!['bash', 'pwsh'].includes(shell)) throw new Error(`${name}: expected an explicit validation shell`);
        scripts.set(`${name}-${jobName}-${index}.${shell === 'bash' ? 'sh' : 'ps1'}`, step.run);
      }
    }
  }
  return scripts;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  mkdirSync(snippets, { recursive: true });
  for (const name of readdirSync(directory).filter(value => /\.ya?ml$/.test(value))) {
    const document = parseDocument(readFileSync(join(directory, name), 'utf8'), { uniqueKeys: true });
    if (document.errors.length) throw new Error(`${name}: ${document.errors.map(value => value.message).join('; ')}`);
    const workflow = document.toJS();
    for (const [file, source] of validateWorkflow(name, workflow)) {
      writeFileSync(join(snippets, file), source);
    }
  }
  console.log('Workflow YAML and release boundaries passed.');
}
