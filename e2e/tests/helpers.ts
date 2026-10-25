import { expect, Page, request } from '@playwright/test';
import { readFileSync } from 'fs';
import { BASE } from '../playwright.config';

export type Fixture = { tenant: string; token: string; courses: Record<string, string> };

export function fixture(): Fixture {
  return JSON.parse(readFileSync('.fixture.json', 'utf8'));
}

/** Open a sample course in the editor and wait for its canvas. */
export async function openCourse(page: Page, name: string) {
  const id = fixture().courses[name];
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
export function slideIds(course: any): string[] {
  return course.course.scenes.flatMap((s: any) => s.slides.map((x: any) => x.id));
}
