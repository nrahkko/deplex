-- Deplex 0.39.0: tekoäly, osa B (kielimalli). Asetukset ovat jarjestelma_asetus-taulussa (ryhmä 'kielimalli', avain
-- salattuna). Profiilin omat valinnat: lisätieto ja vinkit (null = käytössä, kun palvelin sallii) sekä pilvipalvelu,
-- jonka profiili on hyväksynyt (isäntänimi; palvelun vaihtuessa hyväksyntä ei enää päde). Ylläpidon poisto nollaa nämä.
alter table profile_tekoaly alter column kaytossa set default true;
alter table profile_tekoaly
    add column kielimalli_lisatieto boolean,
    add column kielimalli_vinkit boolean,
    add column kielimalli_pilvi text;
