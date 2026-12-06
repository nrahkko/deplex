-- beta.69 (päätös 1.12.2026): Live-tilanne (Ylläpito → Live). Vain määriä: ei tilejä, profiileja, laitteita,
-- kohteita eikä osoitteita.
-- live_minuutti: minuutin kooste. Määrät = enintään samaan aikaan minuutin näytteissä (10 s), tavut = summa
--   asiakkaille lähteneistä striimitavuista (koti = kotiverkko ja mesh, ulos = internet), toisto_s = katseluaika
--   kaikista toistoista yhteensä. Säilytys 35 vrk (ydin siivoaa tunnin välein).
-- live_paiva: paikallisen päivän (kontin TZ, Europe/Helsinki) kooste, säilytys 400 vrk. paivan_kayttajat = eri
--   tilejä päivän aikana (ytimen uudelleenkäynnistys voi jättää määrän alakanttiin; vain määrä tallennetaan).
create table live_minuutti (
    aika timestamptz primary key,
    toistot integer not null default 0,
    tauolla integer not null default 0,
    muunnokset integer not null default 0,
    kayttajat integer not null default 0,
    laitteet integer not null default 0,
    tavut_koti bigint not null default 0,
    tavut_ulos bigint not null default 0,
    huippu_kbps integer not null default 0,
    toisto_s integer not null default 0
);

create table live_paiva (
    paiva date primary key,
    toistot integer not null default 0,
    toistot_aika timestamptz,
    tauolla integer not null default 0,
    muunnokset integer not null default 0,
    kayttajat integer not null default 0,
    paivan_kayttajat integer not null default 0,
    laitteet integer not null default 0,
    tavut_koti bigint not null default 0,
    tavut_ulos bigint not null default 0,
    huippu_kbps integer not null default 0,
    huippu_kbps_aika timestamptz,
    toisto_s integer not null default 0,
    minuutteja integer not null default 0
);
