-- Deplex 0.9.0 (osa 3): yksityisten kirjastojen erillinen Jellyfin-käyttäjä profiilia kohden ("varjokäyttäjä").
-- Sen kansiot ovat vain profiilille sallitut yksityiset kirjastot, joten katseluhistoria ja Jatka katselua pysyvät
-- erillään tavallisesta näkymästä (P5). Salasana ytimen tallennusavaimella salattuna kuten profile.jf_secret.
create table yksityinen_kayttaja (
    profile_id  uuid primary key references profile(id) on delete cascade,
    jf_user_id  text not null,
    jf_secret   bytea not null,
    created_at  timestamptz not null default now()
);

-- Kenelle yksityinen kirjasto on sallittu (ylläpito → Kirjastot → Kuka näkee). Erillään profiilin tavallisesta
-- kirjastolistasta, jotta profiilin muokkaus ("Kaikki jaetut kirjastot") ei koske yksityisiin oikeuksiin.
-- Tunniste on Jellyfinin kirjaston tunniste; nimen vaihto ja poisto päivittävät sen (kirjastot.rs).
create table yksityinen_oikeus (
    profile_id  uuid not null references profile(id) on delete cascade,
    library_id  text not null,
    primary key (profile_id, library_id)
);
