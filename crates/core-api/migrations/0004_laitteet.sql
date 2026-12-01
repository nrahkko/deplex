-- Laitteet (beta.10, päätös 24.10.2026: A2 = pariliitos media.example.org:ssa).
--
-- Televisio (Android TV -sovellus) ei voi käyttää selaimen evästettä. Se saa oman
-- istunnon pariliitoksella: televisio näyttää koodin, kirjautunut käyttäjä hyväksyy sen
-- puhelimella, ja televisio noutaa tunnisteen kerran. Laitteen istunto on tavallinen
-- session-rivi, joten profiilit, PIN-koodit ja Jellyfin-tunnisteet toimivat samoin kuin
-- selaimessa.
--
-- Muutos on lisäävä. Peruutus (paluu beta.9:ään): deploy/0004_laitteet_peruutus.sql.

-- selain = eväste + CSRF; laite = Authorization: Bearer. Tunnisteet eivät käy ristiin.
alter table session add column kind text not null default 'selain'
    constraint session_kind check (kind in ('selain', 'laite'));
-- Käyttäjän antama nimi ("Olohuoneen TV"); vain laitteilla.
alter table session add column device_name text;

create index session_laitteet on session (account_id) where kind = 'laite';

create table device_pairing (
    id           uuid primary key default gen_random_uuid(),
    -- Koodia eikä kyselysalaisuutta tallenneta, vain niiden SHA-256 (kuten istuntotunnisteet).
    code_hash    bytea not null unique,
    poll_hash    bytea not null unique,
    device_name  text not null,
    -- Pyytäjän osoite (Traefikin X-Real-Ip) avointen pariliitosten rajaamiseen.
    client_ip    text,
    created_at   timestamptz not null default now(),
    expires_at   timestamptz not null,
    approved_by  uuid references account(id) on delete cascade,
    approved_at  timestamptz,
    rejected_at  timestamptz,
    -- Tunniste noudettu (vain kerran); istunto luodaan noudettaessa.
    fetched_at   timestamptz,
    session_id   uuid references session(id) on delete set null
);

create index device_pairing_vanhenee on device_pairing (expires_at);
