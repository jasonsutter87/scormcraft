// Skill cards: a lesson in a phone's shape, and the export for one's own app.
import { execFileSync } from 'child_process';
import { createServer } from 'http';
import { mkdtempSync, readFileSync, rmSync } from 'fs';
import { AddressInfo } from 'net';
import { tmpdir } from 'os';
import { extname, join, normalize } from 'path';
import { expect, exported, importCourse, test } from './helpers';

const TYPES: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.xml': 'text/xml', '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml' };
const lesson = JSON.parse(readFileSync('../apps/studio/src/skill-cards.json', 'utf8'));
const shot = (name: string) => (process.env.SHOT ? { path: process.env.SHOT.replace('.png', `-${name}.png`) } : {});

test('New skill cards makes a lesson to change', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'New skill cards' }).click();
  await expect(page).toHaveURL(/[0-9a-f-]{36}/);
  await expect(page.getByText('Would yours last a minute?').first()).toBeVisible();
  await page.screenshot(shot('cards-studio'));
});

test('a mistake in a lesson is said plainly', async ({ page }) => {
  await page.goto('/');
  const wrong = { ...lesson, quiz: [{ question: 'Which?', options: ['One', 'Two'], answer: 'Three' }] };
  await page.locator('.studio-library-head input[type=file]').first().setInputFiles({ name: 'cards.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(wrong)) });
  await expect(page.getByText("question 1: the answer isn't one of its options")).toBeVisible();
});

test('exported for one\'s own app, the example plays it and tells the result', async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), 'scormcraft-cards-'));
  execFileSync('unzip', ['-q', await exported(await importCourse(lesson), 'embed'), '-d', dir]);
  const server = createServer((req, res) => {
    const path = normalize(decodeURIComponent(new URL(req.url!, 'http://x').pathname));
    try { const body = readFileSync(join(dir, path)); res.writeHead(200, { 'content-type': TYPES[extname(path)] ?? 'application/octet-stream' }).end(body); } catch { res.writeHead(404).end(); }
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  try {
    await page.goto(`http://127.0.0.1:${(server.address() as AddressInfo).port}/example.html`);
    await page.getByRole('button', { name: 'Open' }).click();
    const dialog = page.getByRole('dialog', { name: 'Strong passwords' });
    const box = (await dialog.boundingBox())!;
    expect(box.width).toBeLessThan(420);
    expect(box.height).toBeGreaterThan(box.width);
    const it = page.frameLocator('iframe').frameLocator('iframe');
    const next = () => it.getByRole('button', { name: /^Next/ }).click();
    await expect(it.getByText('Would yours last a minute?')).toBeVisible();
    await page.screenshot(shot('cards-hook'));
    for (const card of lesson.cards) {
      await next();
      await expect(it.getByText(card.title)).toBeVisible();
    }
    await page.screenshot(shot('cards-card'));
    for (const [i, pick] of ['True', lesson.quiz[1].options[1], lesson.quiz[2].options[1]].entries()) {
      await next();
      await it.getByText(pick, { exact: true }).click();
      await it.getByRole('button', { name: /submit/i }).click();
      await expect(it.getByText(lesson.quiz[i].explanation)).toBeVisible();
      if (i === 1) await page.screenshot(shot('cards-quiz'));
      await it.getByRole('button', { name: 'Continue' }).click();
    }
    await next();
    await page.screenshot(shot('cards-results'));
    await page.getByRole('button', { name: 'Close' }).click();
    await expect(page.locator('#result')).toContainText('"score":100');
    await expect(page.locator('#result')).toContainText('"passed":true');
  } finally {
    server.closeAllConnections();
    await new Promise((done) => server.close(done));
    rmSync(dir, { recursive: true, force: true });
  }
});
