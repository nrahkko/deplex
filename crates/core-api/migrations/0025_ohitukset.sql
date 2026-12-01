-- beta.46 (päätös 7.11.2026, P-MAINOS A): mainosten ja alkutunnusten ohitus profiilin soitinasetuksissa.
-- ask = soitin näyttää Ohita-painikkeen (oletus), skip = ohitetaan itsestään, off = ei mitään.
alter table profile_player add column skip_ads text not null default 'ask' check (skip_ads in ('ask', 'skip', 'off'));
alter table profile_player add column skip_intros text not null default 'ask' check (skip_intros in ('ask', 'skip', 'off'));
