-- Vikailmoitusten valmiit valinnat (beta.13, päätös 26.10.2026).
--
-- Käyttäjä valitsee ilmoitukseen valmiin vaihtoehdon (esim. "Pätkii tai jää lataamaan"),
-- jolloin tekstiä ei tarvitse kirjoittaa. Koodi (esim. 'patkii') tallentuu tähän; sallitut
-- arvot tarkistaa ydin (ilmoitus.rs, CATEGORIES), ei tietokanta, jotta uusi valinta ei vaadi
-- migraatiota.
--
-- Muutos on lisäävä. Peruutus (paluu beta.12:een): deploy/0006_vikailmoitusten_valinnat_peruutus.sql.

alter table bug_report
    add column category text check (category is null or char_length(category) <= 40);
