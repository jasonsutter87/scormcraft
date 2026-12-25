<?php
// php admin/cli/results.php <id> <learner id> [lti]: what Moodle has for a learner, as JSON.
define('CLI_SCRIPT', true);
require(__DIR__ . '/../../config.php');
global $CFG, $DB;
require_once($CFG->dirroot . '/mod/scorm/locallib.php');
require_once($CFG->libdir . '/gradelib.php');
[, $id, $user] = $argv;
$grade = function ($course, $kind) use ($id, $user) {
    $grades = grade_get_grades($course, 'mod', $kind, $id, $user);
    return isset($grades->items[0]) ? $grades->items[0]->grades[$user]->grade : null;
};
if (($argv[3] ?? '') === 'lti') {
    echo "\n", json_encode(['grade' => $grade($DB->get_field('lti', 'course', ['id' => $id]), 'lti')]), "\n";
    exit;
}
$scorm = $DB->get_record('scorm', ['id' => $id], '*', MUST_EXIST);
$out = ['attempts' => []];
foreach ($DB->get_records('scorm_scoes', ['scorm' => $id, 'scormtype' => 'sco']) as $sco) {
    foreach (scorm_get_all_attempts($id, $user) as $attempt) {
        $n = is_object($attempt) ? $attempt->attemptnumber : $attempt;
        $out['attempts'][$n] = (array)scorm_get_tracks($sco->id, $user, $n);
    }
}
$out['grade'] = $grade($scorm->course, 'scorm');
$cm = get_coursemodule_from_instance('scorm', $id);
$out['completion'] = (int)$DB->get_field('course_modules_completion', 'completionstate', ['coursemoduleid' => $cm->id, 'userid' => $user]);
echo "\n", json_encode($out, JSON_UNESCAPED_SLASHES), "\n";
