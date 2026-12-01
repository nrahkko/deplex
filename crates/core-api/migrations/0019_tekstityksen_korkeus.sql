-- Tekstityksen korkeus (beta.42, pyyntö 4.11.2026: "mahdollisuus säätää tekstitysten korkeutta/sijaintia ruudulla, koska
-- joillakin laitteilla tekstitys jää aika alas" → "mennään A", eli profiiliasetus).
--
-- subtitle_lift = kuinka paljon tekstitystä nostetaan ylöspäin, prosenttia videon korkeudesta (0 = oletus). Käyttöliittymä
-- tarjoaa askeleet 0, 8, 16 ja 24; kanta sallii 0–40, jotta askeleita voi myöhemmin muuttaa ilman migraatiota.
-- Vanha ydin (beta.41 tai vanhempi) ei tunne saraketta: sen insert ei mainitse sitä, joten oletus 0 pätee ja sarake voi jäädä paikalleen
-- paluussa (deploy/0019_tekstityksen_korkeus_peruutus.sql poistaa sen, jos halutaan).
alter table profile_player add column subtitle_lift smallint not null default 0 check (subtitle_lift between 0 and 40);
