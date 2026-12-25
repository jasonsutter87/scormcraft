#!/bin/sh
# A fresh Moodle at http://127.0.0.1:8097 for e2e/tests/moodle.spec.ts.
#   e2e/moodle/up.sh         starts it, from nothing each time
#   e2e/moodle/up.sh down    takes it away
set -e
cd "$(dirname "$0")"
docker rm -fv scormcraft-moodle scormcraft-moodle-db >/dev/null 2>&1 || true
docker network rm scormcraft-moodle >/dev/null 2>&1 || true
[ "$1" = down ] && exit 0
docker build -q -t scormcraft-moodle . >/dev/null
docker network create scormcraft-moodle >/dev/null
docker run -d --name scormcraft-moodle-db --network scormcraft-moodle --tmpfs /var/lib/postgresql/data \
  -e POSTGRES_USER=moodle -e POSTGRES_HOST_AUTH_METHOD=trust -e POSTGRES_DB=moodle postgres:17-alpine -c fsync=off >/dev/null
# Docker on a Mac or Windows knows this name for the computer by itself.
[ "$(uname)" = Linux ] && host=--add-host=host.docker.internal:host-gateway
docker run -d --name scormcraft-moodle --network scormcraft-moodle ${host:-} -p 127.0.0.1:8097:80 scormcraft-moodle >/dev/null
until docker exec scormcraft-moodle-db pg_isready -h 127.0.0.1 -U moodle >/dev/null 2>&1; do sleep 1; done
# A new one each time, kept in the container for the tests.
word="A-1$(openssl rand -hex 12)"
echo "$word" | docker exec -i scormcraft-moodle sh -c 'cat > /etc/moodle-admin'
docker exec -u www-data scormcraft-moodle php admin/cli/install_database.php --agree-license \
  --adminpass="$word" --adminemail=admin@example.com --fullname="SCORMCraft test" --shortname=test | tail -1
echo "Moodle is at http://127.0.0.1:8097. Sign in as admin with $word"
