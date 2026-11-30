// Sign up a test account on the throwaway server, import the sample
// courses, and save the session for every spec.
import { request } from '@playwright/test';
import { readFileSync, writeFileSync } from 'fs';
import { BASE } from './playwright.config';

export default async function setup() {
  const api = await request.newContext({ baseURL: BASE });
  const signup = await api.post('/api/v1/auth/signup', {
    data: { email: 'e2e@scormcraft.test', password: 'correct horse battery', name: 'Tess Tester', organization: 'E2E' },
  });
  if (!signup.ok()) throw new Error(`signup: ${signup.status()} ${await signup.text()}`);
  const body = await signup.json();
  const tenant = body.me.tenants[0].id;
  const auth = { Authorization: `Bearer ${body.token}`, 'x-scormcraft-csrf': '1' };
  const courses: Record<string, string> = {};
  for (const name of ['workplace-safety', 'phishing-awareness', 'customer-service']) {
    const json = readFileSync(`../examples/courses/${name}.json`);
    const r = await api.post(`/api/v1/tenants/${tenant}/import`, { headers: { ...auth, 'content-type': 'application/json' }, data: json });
    if (!r.ok()) throw new Error(`import ${name}: ${r.status()} ${await r.text()}`);
    courses[name] = (await r.json()).course.id;
  }
  writeFileSync('.fixture.json', JSON.stringify({ tenant, token: body.token, courses }, null, 2));
  await api.storageState({ path: '.auth.json' });
  await api.dispose();
}
