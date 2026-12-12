// 0.30.0: Sailfishin lataajan (src/lataaja.h) testiohjelma ilman Silicaa: Qt5 Core + Network + Qml.
// Käyttö: lataaja_testi <palvelin> <tunniste> <kansio> <komento> [json]
//   lisaa <json>       lisää ja odottaa valmista (tai virhettä), tulostaa listan
//   keskeyta <json>    lisää, pysäyttää ensimmäisen edistyksen jälkeen, jatkaa ja odottaa valmista
//   poista <avain>     poistaa, tulostaa listan
//   lista [avain]      tulostaa listan (ja avaimen videon osoitteen)
//   paivita <versio>   Paivitys: <palvelin> on julkaisujen juuri, <kansio> latauskansio; tulostaa tilan ja tiedoston
#include <QCoreApplication>
#include <QJsonDocument>
#include <QTimer>
#include <cstdio>

#include "../src/asetukset.h"
#include "../src/lataaja.h"
#include "../src/paivitys.h"
#include "../src/verkko.h"

static void tulosta(Lataaja *l) {
    std::printf("%s\n", QJsonDocument::fromVariant(l->lista()).toJson(QJsonDocument::Compact).constData());
    std::fflush(stdout);
}

int main(int argc, char *argv[]) {
    QCoreApplication app(argc, argv);
    app.setOrganizationName(QStringLiteral("io.github.nrahkko"));
    app.setApplicationName(QStringLiteral("harbour-deplex"));  // sama kansio kuin sovelluksella (XDG_* testin omat)
    if (argc < 5) return 2;
    if (QString::fromUtf8(argv[4]) == "paivita") {
        Paivitys *p = new Paivitys(&app, QString::fromUtf8(argv[1]), QString::fromUtf8(argv[3]));
        QObject::connect(p, &Paivitys::muuttui, &app, [&]() {
            if (p->tila() == "valmis" || p->tila() == "virhe") {
                std::printf("PAIVITYS %s %s\n", p->tila().toUtf8().constData(), p->tiedosto().toUtf8().constData());
                app.exit(0);
            }
        });
        QTimer::singleShot(60000, &app, [&]() { std::printf("AIKAKATKAISU\n"); app.exit(3); });
        p->lataa(argc > 5 ? QString::fromUtf8(argv[5]) : QString());
        if (p->tila() == "virhe") return 0;  // hylätty heti (tulostettu jo); silmukkaa ei tarvita
        return app.exec();
    }
    Asetukset *a = new Asetukset(&app);
    a->asetaPalvelin(QString::fromUtf8(argv[1]));
    a->tallennaTunniste(QString::fromUtf8(argv[2]), QStringLiteral("testi"), QStringLiteral("Testi"));
    Lataaja *l = new Lataaja(a, new TunnisteNam(a, &app), &app, QString::fromUtf8(argv[3]));
    const QString komento = QString::fromUtf8(argv[4]);
    const QVariantMap tiedot = argc > 5 ? QJsonDocument::fromJson(argv[5]).toVariant().toMap() : QVariantMap();
    QTimer::singleShot(120000, &app, [&]() { std::printf("AIKAKATKAISU\n"); tulosta(l); app.exit(3); });
    auto valmisTaiVirhe = [&]() {
        QObject::connect(l, &Lataaja::muuttui, &app, [&]() {
            for (const QVariant &v : l->lista()) {
                const QString t = v.toMap().value("tila").toString();
                if (t == "valmis" || t == "virhe") { tulosta(l); app.exit(0); }
            }
        });
    };
    if (komento == "lisaa") {
        valmisTaiVirhe();
        const QString v = l->lisaa(tiedot);
        if (!v.isEmpty()) { std::printf("VIRHE %s\n", v.toUtf8().constData()); return 1; }
    } else if (komento == "keskeyta") {
        bool pysaytetty = false;
        const QString avain = tiedot.value("avain").toString();
        QObject::connect(l, &Lataaja::muuttui, &app, [&]() {
            for (const QVariant &v : l->lista()) {
                const QVariantMap m = v.toMap();
                if (!pysaytetty && m.value("tila") == "ladataan" && m.value("ladattu").toDouble() > 0) {
                    pysaytetty = true;
                    l->pysayta(avain);
                    QTimer::singleShot(300, &app, [&]() {
                        std::printf("PYSAYTETTY %s\n", QJsonDocument::fromVariant(l->lista()).toJson(QJsonDocument::Compact).constData());
                        l->jatka(avain);
                    });
                } else if (pysaytetty && (m.value("tila") == "valmis" || m.value("tila") == "virhe")) {
                    tulosta(l);
                    app.exit(0);
                }
            }
        });
        const QString v = l->lisaa(tiedot);
        if (!v.isEmpty()) { std::printf("VIRHE %s\n", v.toUtf8().constData()); return 1; }
    } else if (komento == "poista") {
        l->poista(QString::fromUtf8(argv[5]));
        tulosta(l);
        return 0;
    } else {
        tulosta(l);
        std::printf("VIDEO %s\n", argc > 5 ? l->video(QString::fromUtf8(argv[5])).toUtf8().constData() : "");
        return 0;
    }
    return app.exec();
}
