<?php
// php admin/cli/add.php scorm <file> [popup]: a course with the package in it, and a learner.
// php admin/cli/add.php imscc <file>: a course made from a Common Cartridge.
// php admin/cli/add.php lti <address> <tool id>: a course with a link to a tool.
// Prints what it made as JSON.
define('CLI_SCRIPT', true);
require(__DIR__ . '/../../config.php');
global $CFG, $DB, $USER;
require_once($CFG->libdir . '/testing/generator/lib.php');
require_once($CFG->dirroot . '/course/lib.php');
\core\session\manager::set_user(get_admin());
[, $kind, $file] = $argv;
$make = new testing_data_generator();
$n = bin2hex(random_bytes(4));
$course = $make->create_course(['fullname' => "Test $n", 'shortname' => $n, 'enablecompletion' => 1]);
$word = 'A-1' . bin2hex(random_bytes(12));
$learner = $make->create_user(['username' => "learner$n", 'password' => $word, 'firstname' => 'Lee', 'lastname' => 'Arner']);
$out = ['course' => (int)$course->id, 'learner' => $learner->username, 'learnerid' => (int)$learner->id, 'word' => $word];
if ($kind === 'scorm') {
    $scorm = $make->create_module('scorm', ['course' => $course->id, 'packagefilepath' => '../../../..' . $file, 'popup' => (int)(($argv[3] ?? '') === 'popup'),
        'grademethod' => 1, 'maxgrade' => 100, 'skipview' => 0, 'completion' => 2, 'completionstatusrequired' => 6]);
    $out += ['cmid' => (int)$scorm->cmid, 'scorm' => (int)$scorm->id, 'version' => $DB->get_field('scorm', 'version', ['id' => $scorm->id]),
        'scoes' => array_values($DB->get_records('scorm_scoes', ['scorm' => $scorm->id], 'id', 'id, scormtype, title, launch'))];
} else if ($kind === 'lti') {
    $link = $make->create_module('lti', ['course' => $course->id, 'typeid' => (int)$argv[3], 'toolurl' => $file, 'name' => 'The course', 'grade' => 100,
        'resourcekey' => '', 'password' => '']);
    $out += ['cmid' => (int)$link->cmid, 'lti' => (int)$link->id];
} else {
    require_once($CFG->dirroot . '/backup/util/includes/restore_includes.php');
    chdir($CFG->dirroot . '/backup'); // It opens its templates from here, as its web page does.
    $dir = restore_controller::get_tempdir_name($course->id, get_admin()->id);
    $path = make_backup_temp_directory($dir);
    get_file_packer('application/zip')->extract_to_pathname($file, $path);
    $rc = new restore_controller($dir, $course->id, backup::INTERACTIVE_NO, backup::MODE_GENERAL, get_admin()->id, backup::TARGET_EXISTING_ADDING);
    $out['format'] = $rc->get_format();
    if ($rc->get_status() == backup::STATUS_REQUIRE_CONV) {
        $rc->convert();
    }
    $out['check'] = $rc->execute_precheck() ? 'ok' : $rc->get_precheck_results();
    $rc->execute_plan();
    $rc->destroy();
    rebuild_course_cache($course->id, true);
    $info = get_fast_modinfo($course->id);
    foreach ($info->get_section_info_all() as $s) {
        foreach ($info->sections[$s->section] ?? [] as $id) {
            $cm = $info->get_cm($id);
            $out['content'][get_section_name($course->id, $s)][] = ['type' => $cm->modname, 'name' => $cm->name, 'cmid' => (int)$id, 'indent' => (int)$cm->indent];
        }
    }
    foreach ($DB->get_records_sql('SELECT q.id, q.name, q.qtype, q.questiontext FROM {question} q ORDER BY q.id') as $q) {
        $out['questions'][] = $q;
    }
}
$make->enrol_user($learner->id, $course->id, 'student');
echo "\n", json_encode($out, JSON_UNESCAPED_SLASHES), "\n";
