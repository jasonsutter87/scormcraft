import { test, expect, openCourse } from './helpers';

for (const [label, suffix] of [['SCORM 1.2', 'scorm12'], ['SCORM 2004 (4th edition)', 'scorm2004'], ['xAPI (Tin Can)', 'xapi'], ['cmi5', 'cmi5'], ['Common Cartridge', 'imscc'], ['Website (HTML)', 'web'], ['PowerPoint or Adobe Captivate (.pptx)', 'pptx'], ['Articulate Storyline (.story, experimental)', 'story']]) {
  test(`File > Export downloads a ${label} package`, async ({ page }) => {
    await openCourse(page, 'customer-service');
    await page.getByRole('button', { name: 'File' }).click();
    await page.getByRole('button', { name: 'Export' }).click();
    await page.getByText(label, { exact: true }).click();
    const download = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Download package' }).click();
    const file = await download;
    expect(file.suggestedFilename()).toMatch(['imscc', 'pptx', 'story'].includes(suffix) ? new RegExp(`\\.${suffix}$`) : new RegExp(`-${suffix}\\.zip$`));
    // What a project for another tool couldn't hold is listed.
    if (suffix === 'pptx') await expect(page.getByText(/^What changed on the way out/)).toBeVisible();
  });
}
