import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, relative } from 'node:path';
import type { FullResult, Reporter, TestCase, TestError, TestResult } from '@playwright/test/reporter';

// Writes the run as CTRF JSON (ctrf.io): one entry a test, with what it failed with and where. No dependency.
type Entry = {
  name: string;
  status: string;
  duration: number;
  suite: string;
  filePath: string;
  line?: number;
  message?: string;
  trace?: string;
};

// What a terminal would colour, plain.
const plain = (text?: string) => text?.replace(/\u001b\[[0-9;]*m/g, '');
const here = (file: string) => relative(process.cwd(), file);

export default class CtrfReporter implements Reporter {
  private tests = new Map<string, Entry>();
  private broken: Entry[] = [];
  private start = Date.now();

  constructor(private options: { file: string }) {}

  onTestEnd(test: TestCase, result: TestResult) {
    const status = result.status === 'passed' ? 'passed' : result.status === 'skipped' ? 'skipped' : 'failed';
    const error = result.error;
    // Keyed by the test: a retry replaces the try before it.
    this.tests.set(test.id, {
      name: test.title,
      status,
      duration: result.duration,
      suite: here(test.location.file),
      filePath: here(error?.location?.file ?? test.location.file),
      line: error?.location?.line,
      message: plain(error?.message),
      trace: plain(error?.stack),
    });
  }

  // An error outside any test: a spec file that does not load stops the whole run, so no test of any file reports.
  // It is named here, by its file, so the report says which file is broken rather than being empty.
  onError(error: TestError) {
    const file = error.location?.file;
    this.broken.push({
      name: file ? `${here(file)}: does not load` : 'the run did not start',
      status: 'failed',
      duration: 0,
      suite: file ? here(file) : '',
      filePath: file ? here(file) : '',
      line: error.location?.line,
      message: plain(error.message),
      trace: plain(error.stack),
    });
  }

  onEnd(_result: FullResult) {
    const tests = [...this.tests.values(), ...this.broken];
    const count = (status: string) => tests.filter((t) => t.status === status).length;
    const summary = {
      tests: tests.length,
      passed: count('passed'),
      failed: count('failed'),
      skipped: count('skipped'),
      pending: 0,
      other: 0,
      start: this.start,
      stop: Date.now(),
    };
    mkdirSync(dirname(this.options.file), { recursive: true });
    writeFileSync(this.options.file, JSON.stringify({ results: { tool: { name: 'playwright' }, summary, tests } }, null, 1));
  }
}
