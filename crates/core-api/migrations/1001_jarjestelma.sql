-- Deplex 0.3: järjestelmäasetukset asennusvelhosta ja ylläpidosta (osoite, Seerr, Sonarr, Radarr, OpenSubtitles,
-- OIDC, viritin, kiihdytys, ominaisuuksien kytkimet). Ympäristömuuttuja voittaa aina ja lukitsee ryhmän.
-- `arvo` = julkiset kentät, `salattu` = salaisuudet (API-avaimet, salasanat) ytimen tallennusavaimella salattuna
-- (XChaCha20-Poly1305, käyttötarkoitus "jarjestelma:<ryhmä>").
create table jarjestelma_asetus (
    ryhma text primary key check (ryhma ~ '^[a-z]{2,20}$'),
    arvo jsonb not null default '{}'::jsonb,
    salattu bytea,
    paivitetty timestamptz not null default now()
);
