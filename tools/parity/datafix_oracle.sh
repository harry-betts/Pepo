#!/bin/sh
# Runs tools/parity/oracle/DatafixOracle.java (stdin: TYPE<TAB>version<TAB>SNBT lines) against the vanilla 26.4 server jar.
set -e
here=$(cd "$(dirname "$0")" && pwd)
cache=${PUMPKIN_MC_CACHE:-$HOME/.cache/pumpkin-mc}
cp="$cache/inner/META-INF/versions/26.4/server-26.4.jar:$(find "$cache/libraries" -name '*.jar' | tr '\n' ':')"
classes="$cache/classes/datafix"
if [ ! -f "$classes/DatafixOracle.class" ] || [ "$here/oracle/DatafixOracle.java" -nt "$classes/DatafixOracle.class" ]; then
    mkdir -p "$classes"
    javac -nowarn -d "$classes" -cp "$cp" "$here/oracle/DatafixOracle.java"
fi
exec choom -n 800 -- java -Xmx1g -Dlog4j2.level=error -cp "$classes:$cp" DatafixOracle
