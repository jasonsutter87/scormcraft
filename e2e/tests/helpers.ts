import { tmpdir } from 'os';
import { join } from 'path';
import { APIResponse, expect, Page, request, test as base } from '@playwright/test';

/** `test` that fails when the page throws: a crash in the studio (a Rust
 * panic in the WebAssembly) must never pass unnoticed. */
export const test = base.extend<{ crashes: string[]; skin: 'floating' | 'classic' }>({
  // Most specs were written against the floating toolbar (Workshop and the
  // other floating skins), so they run on it; specs for the Classic ribbon
  // say `test.use({ skin: 'classic' })`.
  skin: ['floating', { option: true }],
  page: async ({ page, skin }, use) => {
    if (skin === 'floating') {
      await page.addInitScript(() => {
        try {
          if (!localStorage.getItem('scormcraft.skin')) {
            const file = JSON.stringify({ format: 'scormskin', version: 1, name: 'Studio', layout: 'floating', tokens: {} });
            localStorage.setItem('scormcraft.skin', JSON.stringify({ id: 'studio', file }));
          }
        } catch { /* blocked */ }
      });
    }
    await use(page);
  },
  crashes: [async ({ page }, use) => {
    const crashes: string[] = [];
    page.on('pageerror', (e) => crashes.push(e.message));
    await use(crashes);
    expect(crashes, 'the page threw').toEqual([]);
  }, { auto: true }],
});
export { expect };
import { mkdtempSync, readFileSync, writeFileSync } from 'fs';
import { BASE } from '../playwright.config';

export type Fixture = { tenant: string; token: string; courses: Record<string, string> };

export function fixture(): Fixture {
  return JSON.parse(readFileSync('.fixture.json', 'utf8'));
}

/** Import a fresh copy of a sample course, so a test never sees another
 * test's edits. Returns its id. */
export async function freshCourse(name: string): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' } });
  const r = await api.post(`/api/v1/tenants/${f.tenant}/import`, {
    headers: { 'content-type': 'application/json' },
    data: readFileSync(`../examples/courses/${name}.json`),
  });
  if (!r.ok()) throw new Error(`import ${name}: ${r.status()} ${await r.text()}`);
  const id = (await r.json()).course.id;
  await api.dispose();
  return id;
}

/** Import `course`, a sample course changed for a test. Returns its id. */
export async function importCourse(course: object): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' } });
  const r = await api.post(`/api/v1/tenants/${f.tenant}/import`, { headers: { 'content-type': 'application/json' }, data: JSON.stringify(course) });
  if (!r.ok()) throw new Error(`import: ${r.status()} ${await r.text()}`);
  const id = (await r.json()).course.id;
  await api.dispose();
  return id;
}

/** Import a course file, such as a SCORM package. Returns the course's id. */
export async function importFile(path: string): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' } });
  const r = await api.post(`/api/v1/tenants/${f.tenant}/import`, { headers: { 'content-type': 'application/zip' }, data: readFileSync(path) });
  if (!r.ok()) throw new Error(`import: ${r.status()} ${await r.text()}`);
  const id = (await r.json()).course.id;
  await api.dispose();
  return id;
}

/** Upload `bytes` as an asset named `name`. Returns the asset. */
export async function uploadAsset(name: string, mime: string, bytes: Buffer): Promise<any> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}`, 'x-scormcraft-csrf': '1' } });
  const r = await api.post(`/api/v1/tenants/${f.tenant}/assets?name=${name}`, { headers: { 'content-type': mime }, data: bytes });
  if (!r.ok()) throw new Error(`upload ${name}: ${r.status()} ${await r.text()}`);
  const asset = await r.json();
  await api.dispose();
  return asset;
}

/** A sample course, as JSON, to change before importing. */
export function sample(name: string): any {
  return JSON.parse(readFileSync(`../examples/courses/${name}.json`, 'utf8'));
}

/** Open a fresh copy of a sample course in the editor and wait for its
 * canvas. Returns the copy's id. */
export async function openCourse(page: Page, name: string) {
  const id = await freshCourse(name);
  await page.goto(`/courses/${id}`);
  await expect(page.getByRole('main', { name: 'Slide canvas' })).toBeVisible();
  return id;
}

/** The course as the server has it now. */
export async function savedCourse(id: string): Promise<any> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await api.get(`/api/v1/tenants/${f.tenant}/courses/${id}`);
  const body = await r.json();
  await api.dispose();
  return body;
}

/** Wait until the top bar says the course is saved. */
export async function waitSaved(page: Page) {
  await expect(page.getByText('Saved', { exact: true })).toBeVisible({ timeout: 15_000 });
}

/** Every slide's id in course order, from the saved course. */
/** A panel's own menu: move it, float it, or open it in a window. */
export async function panelMenu(page: Page, panel: string, item: string) {
  await page.getByRole('button', { name: `Move or float ${panel}`, exact: true }).click();
  await page.getByRole('menuitem', { name: item, exact: true }).click();
}

export function slideIds(course: any): string[] {
  return course.course.scenes.flatMap((s: any) => s.slides.map((x: any) => x.id));
}

/** Asks again when the server says it has built enough exports for now, as a fast machine soon hears. */
export async function patiently(ask: () => Promise<APIResponse>): Promise<APIResponse> {
  for (;;) {
    const r = await ask();
    if (r.status() !== 429) return r;
    await new Promise((done) => setTimeout(done, 1000 * Number(r.headers()['retry-after'] ?? 1)));
  }
}

/** Export a course. Returns the path of the file. */
export async function exported(id: string, format: string): Promise<string> {
  const f = fixture();
  const api = await request.newContext({ baseURL: BASE, extraHTTPHeaders: { Authorization: `Bearer ${f.token}` } });
  const r = await patiently(() => api.get(`/api/v1/tenants/${f.tenant}/courses/${id}/export?format=${format}`));
  expect(r.ok()).toBeTruthy();
  const zip = join(mkdtempSync(join(tmpdir(), 'scormcraft-scorm-')), `course-${format}.zip`);
  writeFileSync(zip, await r.body());
  await api.dispose();
  return zip;
}

/** Three slides: a welcome, another, then one true-or-false question. */
/** That course, greeting its learner by name on the first slide. */
export function greeting() {
  const c = short();
  const name = (n: number, name: string, unnamed: string) => ({ id: `00000000-0000-4000-8000-0000000000e${n}`, name, type: 'string', defaultValue: unnamed, system: true });
  c.variables = [name(1, 'Learner.FirstName', 'friend'), name(2, 'Learner.Name', 'someone')];
  c.scenes[0].slides[0].blocks.push({
    id: '00000000-0000-4000-8000-0000000000e3', type: 'text', content: { en: '<p>Hello %Learner.FirstName%, or %Learner.Name%</p>' },
    position: { x: 40, y: 40 }, size: { width: 600, height: 60 },
  });
  return c;
}

export function short() {
  const c = sample('customer-service');
  c.navigation.mode = 'free';
  const [first, second] = c.scenes;
  c.scenes = [{ ...first, slides: [first.slides[0], first.slides[1], second.slides[1]] }];
  for (const s of c.scenes[0].slides) delete s.completionRule;
  return c;
}
