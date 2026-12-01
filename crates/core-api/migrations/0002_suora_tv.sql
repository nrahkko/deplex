-- Suora TV (beta.5, 19.10.2026). Profiilikohtainen pääsy suoraan lähetykseen.
-- Null = profiilityypin oletus: pää- ja aikuisprofiileilla päällä, lapsiprofiileilla pois
-- (päätös 19.10.2026: lapsille ei suoraa TV:tä, sallittavissa profiilikohtaisesti).
alter table profile add column live_tv boolean;
