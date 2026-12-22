import { test, expect, openCourse } from './helpers';

for (const skin of ['floating', 'classic'] as const) {
  test.describe(skin, () => {
    test.use({ skin });
    test('icons are drawn at a size that can be seen', async ({ page }) => {
      await openCourse(page, 'customer-service');
      // The room each icon's drawing has: its box, less any padding and border.
      const sizes = await page.locator('svg.studio-icon:visible').evaluateAll((icons) => icons.map((icon) => {
        const s = getComputedStyle(icon);
        const edges = [s.paddingLeft, s.paddingRight, s.borderLeftWidth, s.borderRightWidth].reduce((n, v) => n + parseFloat(v), 0);
        return icon.getBoundingClientRect().width - edges;
      }));
      expect(sizes.length).toBeGreaterThan(10);
      expect(Math.min(...sizes)).toBeGreaterThanOrEqual(8);
    });
  });
}
