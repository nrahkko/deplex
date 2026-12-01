-- Media-alusta, ytimen tietokanta (beta 1).
-- Tili = Authentik-tunnus, profiilit sovelluksessa. Katseluhistoria elää
-- Jellyfinissä profiilikohtaisen Jellyfin-käyttäjän alla (vaihtoehto B).

create table account (
    id            uuid primary key default gen_random_uuid(),
    oidc_sub      text not null unique,
    display_name  text not null,
    email         text,
    roles         text[] not null default '{}',
    created_at    timestamptz not null default now(),
    last_login_at timestamptz
);

create table profile (
    id                  uuid primary key default gen_random_uuid(),
    account_id          uuid not null references account(id) on delete cascade,
    name                text not null check (char_length(name) between 1 and 40),
    kind                text not null check (kind in ('owner', 'adult', 'child')),
    avatar_color        text not null default '#d9a441',
    -- Argon2id-tiiviste (PHC-merkkijono), laskettu palvelimen pippurilla.
    pin_hash            text,
    failed_pin_attempts integer not null default 0,
    pin_locked_until    timestamptz,
    lockout_count       integer not null default 0,
    -- Suomen ikärajat: S, 7, 12, 16, 18. Null = ei rajaa.
    max_rating          text check (max_rating in ('S', '7', '12', '16', '18')),
    -- Jellyfin-kirjastojen tunnisteet. Tyhjä = kaikki kirjastot.
    allowed_libraries   text[] not null default '{}',
    theme               text not null default 'yo',
    subtitle_size       text not null default 'm' check (subtitle_size in ('s', 'm', 'l', 'xl')),
    home_layout         jsonb,
    jf_user_id          text,
    -- Jellyfin-käyttäjän salasana salattuna (XChaCha20-Poly1305). Kukaan ei näe sitä.
    jf_secret           bytea,
    created_at          timestamptz not null default now(),
    updated_at          timestamptz not null default now()
);

create unique index profile_yksi_paaprofiili on profile (account_id) where kind = 'owner';
create index profile_tili on profile (account_id);

create table session (
    id                uuid primary key default gen_random_uuid(),
    -- Evästeen arvoa ei tallenneta, vain sen SHA-256.
    token_hash        bytea not null unique,
    account_id        uuid not null references account(id) on delete cascade,
    active_profile_id uuid references profile(id) on delete set null,
    csrf_token        text not null,
    pin_verified_at   timestamptz,
    auth_time         timestamptz not null,
    -- Istunto syntyi uudelleenkirjautumisesta (prompt=login, max_age=0).
    via_reauth        boolean not null default false,
    oidc_sid          text,
    user_agent        text,
    created_at        timestamptz not null default now(),
    last_seen_at      timestamptz not null default now(),
    expires_at        timestamptz not null,
    -- Aktiivisen profiilin Jellyfin-tunniste salattuna ja istunnon oma laite-id.
    jf_token          bytea,
    jf_device_id      text
);

create index session_tili on session (account_id);
create index session_oidc_sid on session (oidc_sid);
create index session_vanhenee on session (expires_at);

create table kv (
    key        text primary key,
    value      jsonb not null,
    updated_at timestamptz not null default now()
);

create table audit_log (
    id         bigserial primary key,
    at         timestamptz not null default now(),
    account_id uuid,
    profile_id uuid,
    event      text not null,
    detail     jsonb
);

create index audit_log_aika on audit_log (at);
