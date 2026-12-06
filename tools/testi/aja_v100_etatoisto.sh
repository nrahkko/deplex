#!/bin/sh
set -e
cd "$(dirname "$0")/../.."
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
sh tools/testi/kaynnista.sh
python3 tools/testi/etatoisto_testi.py
