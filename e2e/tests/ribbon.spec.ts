import { test, expect, openCourse } from './helpers';

// The Classic skin lays the editor out like an Office app: a File button and
// tabs over a ribbon of groups, a strip of open views, and a docked panel.

test.use({ skin: 'classic' });

test('Classic is a ribbon app: File, tabs, groups, open views and a docked panel', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await expect(page.getByRole('button', { name: 'File', exact: true })).toBeVisible();
  const tabs = page.getByRole('tablist', { name: 'Ribbon' }).getByRole('tab');
  await expect(tabs).toHaveText(['Home', 'Insert', 'Slides', 'Design', 'Transitions', 'Animations', 'View', 'Help']);
  await expect(page.getByRole('group', { name: 'Clipboard' })).toBeVisible();
  await expect(page.getByRole('tablist', { name: 'Open views' })).toBeVisible();
  // The side panel is docked, with Triggers and Slide Properties in sections.
  const dock = page.getByRole('complementary', { name: 'Side panel' });
  await expect(dock.getByRole('button', { name: 'Triggers', exact: true })).toHaveAttribute('aria-expanded', 'true');
  await expect(dock.getByRole('button', { name: 'Slide Properties' })).toHaveAttribute('aria-expanded', 'true');
  await dock.getByRole('button', { name: 'Triggers', exact: true }).click();
  await expect(dock.getByRole('button', { name: 'Triggers', exact: true })).toHaveAttribute('aria-expanded', 'false');
});

test('the arrow keys move between tabs, and a button on a tab does its job', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('tab', { name: 'Home' }).focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('tab', { name: 'Insert' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tab', { name: 'Insert' })).toBeFocused();
  await page.keyboard.press('End');
  await expect(page.getByRole('tab', { name: 'Help' })).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('tab', { name: 'Home' })).toBeFocused();
  await page.getByRole('tab', { name: 'Insert' }).click();
  const before = await page.locator('.canvas-hit').count();
  await page.getByRole('button', { name: 'Add a text box' }).click();
  await expect(page.locator('.canvas-hit')).toHaveCount(before + 1);
  // Selecting something brings up the Format tab.
  await expect(page.getByRole('tab', { name: 'Format' })).toBeVisible();
});

test('File opens the backstage, and the view tab switches Story View', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('button', { name: 'File', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'File' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Recent' })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByRole('tab', { name: 'Story View' }).click();
  await expect(page.locator('.story-title', { hasText: 'Story View' })).toBeVisible();
});

// The ribbon never scrolls sideways or overlaps itself: groups that don't fit
// fold into a button, and every group keeps its caption.
for (const width of [1600, 1280, 1100]) {
  test(`no tab of the ribbon scrolls, clips or overlaps at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await openCourse(page, 'workplace-safety');
    for (const name of ['Home', 'Insert', 'Slides', 'Design', 'Transitions', 'Animations', 'View', 'Help']) {
      await page.getByRole('tab', { name, exact: true }).click();
      const body = page.locator('#ribbon-panel');
      await expect(body).toBeVisible();
      // Let the groups measure themselves and fold.
      await page.waitForTimeout(400);
      const report = await body.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const groups = [...el.querySelectorAll(':scope > .ribbon-group')].map((g) => {
          const r = g.getBoundingClientRect();
          const label = g.querySelector(':scope > .ribbon-group-label') as HTMLElement | null;
          const fold = g.querySelector(':scope > .ribbon-fold') as HTMLElement | null;
          return { name: g.getAttribute('aria-label'), left: r.left, right: r.right, label: label && label.offsetParent ? label.getBoundingClientRect() : null, fold: !!fold && !!fold.offsetParent };
        });
        const scrolling = [el, ...el.querySelectorAll('*')].filter((e) => {
          const s = getComputedStyle(e);
          return (s.overflowX === 'auto' || s.overflowX === 'scroll') && e.scrollWidth > e.clientWidth && !e.closest('.gallery-panel');
        }).map((e) => e.className);
        return { right: box.right, scrollW: el.scrollWidth, clientW: el.clientWidth, bottom: box.bottom, groups, scrolling, page: document.documentElement.scrollWidth, win: window.innerWidth };
      });
      const where = `${name} at ${width}px`;
      // Groups fold only when they don't fit: the Home tab fits in 1600px.
      if (width === 1600 && name === 'Home') {
        expect(report.groups.filter((g) => g.fold).map((g) => g.name), `${where}: groups folded with room to spare`).toEqual([]);
      }
      expect(report.scrolling, `${where}: a scrollbar in the ribbon`).toEqual([]);
      expect(report.scrollW, `${where}: the ribbon is wider than the window`).toBeLessThanOrEqual(report.clientW + 1);
      expect(report.page, `${where}: the page scrolls sideways`).toBeLessThanOrEqual(report.win);
      let prev = -Infinity;
      for (const g of report.groups) {
        expect(g.left, `${where}: ${g.name} overlaps the group before it`).toBeGreaterThanOrEqual(prev - 1);
        expect(g.right, `${where}: ${g.name} runs past the window`).toBeLessThanOrEqual(report.win + 1);
        prev = g.right;
        if (!g.fold) {
          expect(g.label, `${where}: ${g.name} has no caption`).not.toBeNull();
        }
      }
    }
  });
}

test('the Design tab\'s theme gallery opens all themes in a panel, applies from there, and Escape closes it', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('tab', { name: 'Design', exact: true }).click();
  const gallery = page.getByRole('group', { name: 'Themes' });
  await expect(gallery).toBeVisible();
  // A fixed window of tiles with scroll buttons; no card sits over them.
  await expect(gallery.getByRole('button', { name: 'Themes: scroll up' })).toBeVisible();
  await expect(gallery.getByRole('button', { name: 'Applied' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Apply to this course' })).toHaveCount(0);
  const more = gallery.getByRole('button', { name: 'Themes: show all' });
  await more.click();
  const panel = page.getByRole('dialog', { name: 'Themes' });
  await expect(panel).toBeVisible();
  await expect(panel.getByRole('button', { name: 'Apply to this course' }).first()).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(panel).toBeHidden();
  await expect(more).toBeFocused();
});

test('the status bar keeps the labelled Desktop and Phone toggle in the Classic layout', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  const bar = page.locator('footer.statusbar');
  const phone = bar.getByRole('button', { name: 'Phone', exact: true });
  await expect(bar.getByRole('button', { name: 'Desktop', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await phone.click();
  await expect(phone).toHaveAttribute('aria-pressed', 'true');
  // The small icons in the strip of open views follow.
  await expect(page.locator('.doctabs').getByRole('button', { name: 'Phone', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('the inspector shows a theme colour by name, never as var(--pd-…)', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  const dock = page.getByRole('complementary', { name: 'Side panel' });
  await expect(dock.getByText('Background', { exact: true })).toBeVisible();
  const values = await dock.locator('input[type=text]').evaluateAll((els) => els.map((e) => (e as HTMLInputElement).value));
  expect(values).toContain('Theme text');
  expect(values.filter((v) => v.includes('var('))).toEqual([]);
});

test('the Animations pane names every object, including blocks inside rows and columns', async ({ page }) => {
  await openCourse(page, 'workplace-safety');
  await page.getByRole('tab', { name: 'Animations', exact: true }).click();
  await page.getByRole('button', { name: /Animation pane: effects/ }).click();
  const pane = page.getByRole('complementary', { name: 'Animations' });
  for (const slide of [/^Slide 2:/, /^Slide 3:/, /^Slide 4:/]) {
    await page.getByRole('button', { name: slide }).click();
    await expect(pane.locator('.anim-list li').first()).toBeVisible();
    await expect(pane.getByText('Missing object')).toHaveCount(0);
  }
});
