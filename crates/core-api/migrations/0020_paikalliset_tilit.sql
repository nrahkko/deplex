-- Paikalliset tilit ja asennusvelho (Deplex J3, päätös P4 B: paikalliset tilit oletuksena, OIDC valinnaisena).
-- Tili voi olla 'oidc' (kuten tähän asti) tai 'local' (sähköposti + salasana, valinnainen TOTP).
-- Profiilit, PIN ja istunnot eivät tiedä, kumpi on käytössä (Account-abstraktio).
alter table account
    add column auth_kind       text not null default 'oidc' check (auth_kind in ('oidc', 'local')),
    -- Kirjautumistunnus (paikalliset tilit): pieniä kirjaimia, numeroita, . _ -; 3–32 merkkiä. Sähköposti on valinnainen.
    add column username        text check (username ~ '^[a-z0-9._-]{3,32}$'),
    -- Argon2id (PHC-merkkijono). Vain paikallisilla tileillä.
    add column password_hash   text,
    -- TOTP-salaisuus sinetöitynä palvelimen avaimella (crypto::seal), ei selväkielisenä.
    add column totp_secret     text,
    add column totp_enabled    boolean not null default false,
    add column failed_logins   integer not null default 0,
    add column login_locked_until timestamptz;

-- Käyttäjätunnus ja sähköposti ovat kumpikin kirjautumistunnuksia: yksi tili per tunnus ja per osoite.
create unique index account_local_username_idx on account (username) where auth_kind = 'local';
create unique index account_local_email_idx on account (lower(email)) where auth_kind = 'local' and email is not null;

-- Ytimen omat asetukset (asennusvelhon tila, velhossa luodut kirjastot, myöhemmin muut).
create table app_setting (
    key        text primary key,
    value      jsonb not null,
    updated_at timestamptz not null default now()
);

-- Kutsut (perheenjäsenet paikallisilla tileillä): ylläpitäjä luo linkin, kutsuttu asettaa salasanan.
create table invite (
    id          uuid primary key default gen_random_uuid(),
    token_hash  bytea not null unique,
    name        text not null check (char_length(name) between 1 and 40),
    email       text,
    roles       text[] not null default '{user}',
    created_by  uuid not null references account(id) on delete cascade,
    created_at  timestamptz not null default now(),
    expires_at  timestamptz not null,
    used_at     timestamptz,
    account_id  uuid references account(id) on delete set null
);
