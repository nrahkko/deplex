// Deplex Sailfish OS -sovellus (0.23.0, natiivi Silica). Käyttöliittymä on QML:ää (qml/), tämä tiedosto:
//  - tallentaa palvelimen osoitteen ja laitetunnisteen (QSettings, vain käyttäjän luettavissa),
//  - lisää laitetunnisteen (Authorization: Bearer) jokaiseen pyyntöön, joka menee omalle palvelimelle: sekä QML:n
//    XMLHttpRequestiin että Image-elementtien kuviin. Muille palvelimille tunnistetta ei lähetetä.
// Videot toistetaan allekirjoitetuilla osoitteilla, jotka eivät tarvitse tunnistetta.

#ifdef DEPLEX_EI_SAILFISHAPP
#include <QGuiApplication>
#include <QQuickView>
#else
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

namespace {

class TunnisteNam : public QNetworkAccessManager {
public:
    TunnisteNam(Asetukset *a, QObject *parent) : QNetworkAccessManager(parent), m_asetukset(a) {}

protected:
    QNetworkReply *createRequest(Operation op, const QNetworkRequest &req, QIODevice *data) override {
        QNetworkRequest r(req);
        r.setRawHeader("User-Agent", QByteArray("DeplexSailfish/") + DEPLEX_VERSIO);
        if (m_asetukset->omaPalvelin(r.url()) && !m_asetukset->tunniste().isEmpty())
            r.setRawHeader("Authorization", QByteArray("Bearer ") + m_asetukset->tunniste().toUtf8());
        return QNetworkAccessManager::createRequest(op, r, data);
    }

private:
    Asetukset *m_asetukset;
};

class TunnisteNamTehdas : public QQmlNetworkAccessManagerFactory {
public:
    explicit TunnisteNamTehdas(Asetukset *a) : m_asetukset(a) {}
    QNetworkAccessManager *create(QObject *parent) override { return new TunnisteNam(m_asetukset, parent); }

private:
    Asetukset *m_asetukset;
};

} // namespace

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
