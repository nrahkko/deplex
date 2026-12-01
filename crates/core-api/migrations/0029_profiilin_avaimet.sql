-- beta.58 (päätös 10.11.2026, valinta B): profiilin avaus pääsyavaimella (Face ID, Touch ID, sormenjälki).
-- Avain sidotaan profiiliin ja osoitteeseen (rp_id = MEDIA_PUBLIC_URL:n nimi). PIN-koodi jää varalle.
-- Julkinen avain tallennetaan SubjectPublicKeyInfo-muodossa (DER); yksityinen avain ei koskaan poistu laitteelta.
create table profile_passkey (
    id uuid primary key,
    account_id uuid not null references account(id) on delete cascade,
    profile_id uuid not null references profile(id) on delete cascade,
    credential_id bytea not null unique,
    public_key bytea not null,
    alg integer not null,
    sign_count bigint not null default 0,
    name text not null,
    created_at timestamptz not null default now(),
    last_used_at timestamptz
);
create index profile_passkey_profiili on profile_passkey (profile_id);
