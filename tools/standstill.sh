#!/bin/bash
# Runs beside the tests on Windows. When no test has ended for a while it says what every thread does and who has the processor:
# tools/standstill.sh out.txt, where the words of the tests go. Read what it says with: tools/standstill.sh read log.txt PROGRAM,
# the rustcut_engine-*.exe or rustcut-*.exe before llvm-strip, on the build machine.
if [ "$1" = read ]; then
    names=$(mktemp)
    case $3 in *rustcut_engine*) m=tests_engine ;; *) m=tests_window ;; esac
    grep -oE "$m\+0x[0-9a-f]+" "$2" | sort -u | while read -r at; do
        echo "$at $(llvm-symbolizer --relative-address --obj="$3" "${at#*+}" | paste -sd' ' | cut -c1-240)"
    done > "$names"
    awk 'NR == FNR { n = $1; $1 = ""; name[n] = $0; next } { for (n in name) if ((i = index($0, n)) && substr($0, i + length(n), 1) !~ /[0-9a-f]/) { $0 = $0 "  " name[n]; break } print }' "$names" "$2"
    rm "$names"
    exit
fi
cdb='/c/Program Files (x86)/Windows Kits/10/Debuggers/x64/cdb.exe'
[ -x "$cdb" ] || echo "no cdb here, there will be no stacks"
last=0 told=0
while sleep 10; do
    now=$(grep -cE '\.\.\. (ok|FAILED)' "$1" 2> /dev/null || true)
    [ "$now" = "$last" ] || { last=$now since=$SECONDS; continue; }
    [ $((SECONDS - ${since:-0})) -gt 90 ] && [ $told -lt 6 ] || continue
    told=$((told + 1)) since=$((SECONDS - 45))
    echo "STANDSTILL $told, $(date -u +%T), $now tests are over"
    typeperf -sc 3 '\Processor(_Total)\% Processor Time' '\Processor(_Total)\% Privileged Time' '\Memory\Available MBytes' '\Memory\Pages/sec' \
        '\PhysicalDisk(_Total)\% Idle Time' '\PhysicalDisk(_Total)\Disk Bytes/sec' '\System\Processor Queue Length' | tr -d '\r' | grep '^"'
    # twice, so one sees who works and who waits
    for i in 1 2; do
        powershell -NoProfile -Command 'Get-Process | Sort-Object CPU -Descending | Select-Object -First 12 Name, Id, @{n="Seconds";e={[int]$_.CPU}}, @{n="MB";e={[int]($_.WorkingSet64/1MB)}}, @{n="Threads";e={$_.Threads.Count}} | Format-Table -AutoSize'
        [ $i = 2 ] || sleep 5
    done
    powershell -NoProfile -Command 'Get-CimInstance Win32_Process | Where-Object { $_.Name -like "ff*.exe" } | ForEach-Object { "$($_.ProcessId) $($_.CreationDate) $($_.CommandLine)" }' | cut -c1-400
    id=$(powershell -NoProfile -Command '(Get-Process tests_*).Id' | tr -d '\r' | head -1)
    # -pv only looks, the program goes on afterwards
    [ ! -x "$cdb" ] || timeout 60 "$cdb" -pv -p "$id" -c '!runaway 7; ~*kn 40; qd' 2>&1 | tr -d '\r' | grep -vE '^(ModLoad|\*\*\*|$)'
    echo "END OF STANDSTILL $told"
done
