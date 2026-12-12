// Deplex Sailfish OS -sovellus (0.23.0, natiivi Silica). Käyttöliittymä on QML:ää (qml/), tämä tiedosto:
//  - tallentaa palvelimen osoitteen ja laitetunnisteen (QSettings, vain käyttäjän luettavissa),
//  - lisää laitetunnisteen (Authorization: Bearer) jokaiseen pyyntöön, joka menee omalle palvelimelle: sekä QML:n
//    XMLHttpRequestiin että Image-elementtien kuviin (verkko.h). Muille palvelimille tunnistetta ei lähetetä.
//  - 0.30.0: offline-lataukset (lataaja.h) ja päivitysilmoituksen paketin lataus (paivitys.h, ilman tunnistetta).
// Videot toistetaan allekirjoitetuilla osoitteilla, jotka eivät tarvitse tunnistetta.

#include <QGuiApplication>
#include <QQuickView>
#ifndef DEPLEX_EI_SAILFISHAPP
#include <sailfishapp.h>
#endif

#include <QFile>
#include <QNetworkAccessManager>
#include <QNetworkRequest>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQmlNetworkAccessManagerFactory>
#include <QUrl>

#include "asetukset.h"
#include "lataaja.h"
#include "paivitys.h"
#include "verkko.h"

int main(int argc, char *argv[]) {
#ifdef DEPLEX_EI_SAILFISHAPP
    QGuiApplication *app = new QGuiApplication(argc, argv);
    QQuickView *view = new QQuickView;
#else
    QGuiApplication *app = SailfishApp::application(argc, argv);
    QQuickView *view = SailfishApp::createView();
#endif
    // Sama kuin .desktop-tiedoston [X-Sailjail]-osiossa: asetushakemisto ~/.config/io.github.nrahkko/harbour-deplex/.
    app->setOrganizationName(QStringLiteral("io.github.nrahkko"));
    app->setApplicationName(QStringLiteral("harbour-deplex"));
    app->setApplicationVersion(QStringLiteral(DEPLEX_VERSIO));

    Asetukset *asetukset = new Asetukset(app);
    TunnisteNamTehdas tehdas(asetukset);
    view->engine()->setNetworkAccessManagerFactory(&tehdas);
    view->rootContext()->setContextProperty(QStringLiteral("asetukset"), asetukset);
    // 0.30.0: offline-lataukset (matkaversiot sovelluksen omaan kansioon).
    Lataaja *lataaja = new Lataaja(asetukset, new TunnisteNam(asetukset, app), app);
    view->rootContext()->setContextProperty(QStringLiteral("lataaja"), lataaja);
    view->rootContext()->setContextProperty(QStringLiteral("paivitys"), new Paivitys(app));
    view->rootContext()->setContextProperty(QStringLiteral("sovellusVersio"), QStringLiteral(DEPLEX_VERSIO));
#ifdef DEPLEX_EI_SAILFISHAPP
    QObject::connect(view->engine(), &QQmlEngine::quit, app, &QGuiApplication::quit);
    view->setSource(QUrl::fromLocalFile(QStringLiteral("qml/harbour-deplex.qml")));
#else
    view->setSource(SailfishApp::pathToMainQml());
#endif
    view->show();
    return app->exec();
}
