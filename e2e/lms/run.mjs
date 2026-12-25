// Try SCORM packages in the small LMS of the tests, in your own browser:
//
//   node e2e/lms/run.mjs course-scorm12.zip course-scorm2004.zip
import lib from './lms.cjs';

const zips = process.argv.slice(2);
if (!zips.length) {
  console.error('Give it SCORM packages: node e2e/lms/run.mjs course.zip');
  process.exit(2);
}
const lms = new lib.Lms();
for (const zip of zips) lms.add(zip);
console.log(`A simple LMS is at ${await lms.start(Number(process.env.PORT ?? 8099))}. Press Ctrl+C to stop it.`);
process.on('SIGINT', () => lms.stop().then(() => process.exit()));
