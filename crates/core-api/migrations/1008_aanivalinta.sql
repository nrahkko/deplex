-- Deplex 0.41.0: profiilin valitsema ääniraita muistetaan sarjalle (jaksot) tai elokuvalle. Raidan järjestysnumero
-- vaihtelee jaksojen välillä, joten muistetaan kieli ja laji (tavallinen, kuvailutulkkaus, kommentaari); kielettömälle
-- raidalle järjestysnumero. Rivi syntyy vain, kun profiili valitsee raidan itse.
create table aanivalinta (
    profile_id uuid not null references profile (id) on delete cascade,
    kohde text not null,
    kieli text,
    laji text not null default 'main',
    raita integer,
    paivitetty timestamptz not null default now(),
    primary key (profile_id, kohde)
);
