<?php
unset($CFG);
global $CFG;
$CFG = new stdClass();
$CFG->dbtype = 'pgsql';
$CFG->dblibrary = 'native';
$CFG->dbhost = 'scormcraft-moodle-db';
$CFG->dbname = $CFG->dbuser = 'moodle';
$CFG->dbpass = ''; // Only these two containers can reach it.
$CFG->prefix = 'm_';
$CFG->wwwroot = getenv('MOODLE_URL') ?: 'http://127.0.0.1:8097';
$CFG->dataroot = '/var/www/moodledata';
$CFG->directorypermissions = 02777;
$CFG->admin = 'admin';
$CFG->noemailever = true;
// SCORMCraft's server is on this machine too, on a port of its own.
$CFG->curlsecurityblockedhosts = $CFG->curlsecurityallowedport = '';
// Whatever Moodle has to say about a package, the tests should hear.
$CFG->debug = E_ALL;
$CFG->debugdisplay = 0;
require_once(__DIR__ . '/public/lib/setup.php');
