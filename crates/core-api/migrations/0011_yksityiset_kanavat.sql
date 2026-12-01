-- Yksityiset omat kanavat (beta.31, päätös 2.11.2026). Pääprofiili voi merkitä omia kanaviaan
-- yksityisiksi ja asettaa tilille erillisen PIN-koodin. Yksityiset kanavat ovat piilossa kaikilta
-- (myös pääprofiililta), kunnes PIN syötetään. Avaus koskee yhtä laitetta (istunto + profiili),
-- kestää 30 minuuttia viimeisestä käytöstä ja on vain ytimen muistissa (uudelleenkäynnistys
-- lukitsee). Kun PIN on asetettu, myös Omat kanavat -hallinta (listojen selaus) vaatii avauksen.

alter table oma_kanava add column yksityinen boolean not null default false;

-- Tilin yksityinen PIN (Argon2id palvelimen pippurilla kuten profiilien PIN-koodit) ja
-- arvailusuoja: 5 väärää yritystä lukitsee 15 min, 30 min, 1 h, … enintään vuorokauden.
create table oma_yksityisyys (
    account_id     uuid primary key references account(id) on delete cascade,
    pin_hash       text not null,
    vaarat         integer not null default 0 check (vaarat >= 0),
    lukittu_asti   timestamptz,
    lukituksia     integer not null default 0 check (lukituksia >= 0),
    created_at     timestamptz not null default now(),
    updated_at     timestamptz not null default now()
);
