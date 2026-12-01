-- beta.52 (päätös 9.11.2026): television kioskitila.
-- Kioski = liitetyn television tila: istunto pysyy liittäjän tilillä, ja kioski_profile_id kertoo, minkä profiilin
-- nimissä suora TV näytetään. Profiilin poisto päättää kioskin (istunto poistuu), jotta televisio ei putoa
-- omistajan profiilivalintaan. Kioskitelevisiolla koodilla kirjautuneen katsojan istunto on vierasistunto
-- (kioski_vieras), jonka tyhjäkäynti on lyhyt (MEDIA_KIOSKI_VIERAS_IDLE_MINUTES).
alter table session add column kioski_profile_id uuid references profile(id) on delete cascade;
alter table session add column kioski_vieras boolean not null default false;
-- Pariliitos, jonka kioskitelevisio aloitti (Kirjaudu): hyväksytystä istunnosta tulee vierasistunto.
alter table device_pairing add column kioski_istunto uuid;
