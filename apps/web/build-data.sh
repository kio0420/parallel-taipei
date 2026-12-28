#!/bin/sh
# Runs the day and puts what the page needs in public/data/ (not in version control).
set -eu
cd "$(dirname "$0")/../.."
out=apps/web/public/data
mkdir -p "$out" data/cache
zcat data/city/metro/od_calibration.csv.gz | cargo run --locked --release -q -p city-cli -- metro data/city/metro/network.json \
  --replay "$out/day.json" --station-hours data/cache/station_hours.csv > /dev/null
python3 pipeline/validation/metro_station_hours.py data/cache/station_hours.csv data/city/metro/od_validation.csv.gz --json "$out/validation.json"
python3 pipeline/validation/targets.py json "$out/targets.json"
cp data/city/basemap/taipei_districts.json "$out/basemap.json"
python3 pipeline/scenarios/report.py web "$out/cities"
