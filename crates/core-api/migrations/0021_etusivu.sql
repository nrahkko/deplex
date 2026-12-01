-- Etusivun rivit profiileittain (beta.43, päätös 7.11.2026, vikailmoitus 7.11. klo 9.44: "Muokkaa etusivun
-- media näkymää … siten että niiden järjestystä voi muokata asetuksista ja voi lisätä esimerkiksi omat/suosikit
-- tai kategorian mukaan sarjoja tai elokuvia … myös live tv lle oma").
--
-- Numero 0020 on varattu Deplexin paikallisille tileille (Deplex j3, migraatio 0020), siksi tämä on 0021.
--
-- rows = JSON-taulukko rivejä järjestyksessä, esim.
--   [{"kind":"resume"},{"kind":"services"},{"kind":"latest","library":"<id>"},
--    {"kind":"genre","genre":"Komedia","type":"movie"},{"kind":"livetv","channels":["<id>",…]}]
-- Rivi puuttuu taulusta = oletusjärjestys (sama kuin beta.42). Vanha ydin (beta.42) ei tunne taulua eikä koske siihen,
-- joten paluu ei vaadi tämän poistamista (deploy/0021_etusivu_peruutus.sql poistaa sen, jos halutaan).
create table profile_home (
    profile_id  uuid primary key references profile(id) on delete cascade,
    rows        jsonb not null,
    updated_at  timestamptz not null default now()
);
