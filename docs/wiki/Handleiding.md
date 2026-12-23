# Handleiding Open Pointcloud Studio

Deze handleiding beschrijft de native Rust-versie die na [v0.9.5](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/tag/v0.9.5) uitkomt, met de gedeelde OpenAEC-vormgeving van titelbalk, tabbladen, panelen, instellingen en het menu **Bestand**. De afbeeldingen tonen die vormgeving in de Nederlandse interface en het thema Licht, met twee gegenereerde voorbeeldscènes: een huis met tuin (`building.laz`) en twee kamers met elk een scannerstation en een panoramafoto (`rooms.e57`), beschreven in [TEST_DATA](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/blob/main/native/TEST_DATA.md#generated-demo-scenes). De ontwikkelversie waarmee ze zijn gemaakt, toont midden in de statusbalk nog v0.9.5. Installeer het pakket voor Windows, macOS of Linux via [Releases](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/releases/latest). De applicatie draait zonder browser of webview.

## 1. Oriëntatie

![Het venster met de titelbalk, de tabbladen Bestand en Start, de Start-ribbon, de tabbladen 3D-model, Begane grond, Doorsnede A en Voortuin boven de scène, de projectbrowser met building.laz, een gegenereerd huis met tuin in de 3D-weergave en de eigenschappen van de scan](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/overzicht.png)

Bovenaan staat de titelbalk; rechts daarin staan snelknoppen voor importeren, een scanmap openen, exporteren, ongedaan maken en opnieuw uitvoeren, en **Instellingen**. Daaronder staan de tabbladen **Bestand** en **Start**. De **Start**-ribbon bevat de groepen BESTAND, NAVIGATIE, SELECTIE, SNEDEBOX, OPPERVLAK, TEKENING, METEN, ANNOTATIE, INDEX en EXPORT. Op een smaller venster klappen hele groepen van rechts in tot een knop met een uitklapmenu.

**Bestand** opent een menu met **Nieuw**, directe acties (**Puntenwolk importeren**, **Scanmap openen**, **Tekening (DXF/DWG)…**, **3D BAG-gebouwen…** en vijf exports), **Alle exportopties…**, **Werkruimte**, **Extensies** en **Over**. Onderaan staan **Instellingen…**, **Terug naar model** en **Afsluiten**.

Links staat de **Projectbrowser** met de groepen SCANS, KLASSEN, VIEWS, BLADEN en BCF. Onder de ribbon loopt een strook met tabbladen: het 3D-model, geopende views en tekeningen, bladen en foto's. Rechts toont **Eigenschappen** informatie over de actieve scan en de instellingen van het gereedschap dat in gebruik is. De statusbalk onderaan toont onder meer het aantal punten, de selectie, de zoom en het geheugengebruik.

De knop **Weergave** onder de **kijkkubus**, rechtsboven in de 3D-weergave, opent de weergaveopties: CAMERA, KLEUR, DETAIL, **Eye-dome** en **Scanposities**. Zo heeft de ribbon maar één hoofdtabblad.

![Het paneel Weergave onder de kijkkubus, geopend met de rijen CAMERA, KLEUR met Hoogte gekozen, DETAIL met Puntgrootte en Punten in beeld, Eye-dome en Scanposities; het huis en de tuin zijn op hoogte gekleurd, van blauw laag naar rood hoog](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/weergave.png)

## 2. Scan openen en navigeren

1. Klik **Openen** in de groep BESTAND of kies **Bestand → Puntenwolk importeren**. Kies een LAS-, LAZ-, E57-, PLY-, PCD-, PTX-, PTS- of tekstbestand. Een map met scans (**Scanmap openen**) of een `.rcp`-projectbestand kan ook worden geopend of op het venster worden gesleept.
2. Bij een grote scan verschijnt eerst een voorbeeld. De strook boven het model laat zien hoe de rest wordt ingelezen en geïndexeerd, met een knop om te annuleren. De oorspronkelijke scan blijft ongewijzigd.
3. Gebruik het **muiswiel** om bij de aanwijzer te zoomen, de **middelste of rechter muisknop** om te pannen en **Alt + linkersleep** of **Shift + middelsleep** om te draaien. Met **F** of **Alles tonen** breng je het hele model in beeld. Met **Pan** in de groep NAVIGATIE pan je ook met de linkermuisknop.
4. Klik op een vlak of hoek van de **kijkkubus** voor een vaste richting. Het knopje eronder wisselt tussen **PERSP** (perspectief) en **ORTHO** (orthografisch).
5. Onder **Weergave** kies je bij KLEUR **RGB**, **Hoogte**, **Intensiteit** of **Klasse**, en stel je bij DETAIL **Puntgrootte** en **Punten in beeld** in. Sleep de schuifregelaar of typ het exacte aantal punten in het veld ernaast en druk op Enter. Geeft een virtueel Windows-bureaublad een traag of zwart 3D-beeld, probeer dan 50000 voordat je de scan opent. De rij CAMERA heeft **Iso**, **Boven**, **Voor**, **Rechts**, **Alles tonen**, **Selectie tonen** en **Stations passen**.

Klik links in de projectbrowser op een scan om die actief te maken; de eigenschappen van die scan verschijnen rechts. Voor scans vanaf één miljoen punten maakt de app een herbruikbare octree-index op schijf. De 3D-weergave leest uit die index detail voor de huidige camera. De zichtbare scanlagen delen het ingestelde aantal **Punten in beeld**. Verberg andere lagen om de actieve scan meer van dit budget te geven. Bij **Eigenschappen → Algemeen → In beeld** zie je hoeveel punten van de actieve scan voor de huidige weergave zijn geladen. Dat maakt ook scans van vele gigabytes hanteerbaar, afhankelijk van opslag, RAM en GPU. Een ongewijzigd bestand gebruikt bij een volgende opening de bestaande index.

**Alle punten in een deel van een grote scan bekijken**

1. Selecteer de scan in de Projectbrowser en zet de snedebox om het gebied dat je wilt bekijken.
2. Kies **Bestand → Snedebox exporteren…** en sla de uitsnede op als een nieuw LAZ-bestand. Studio leest daarvoor de bronpunten binnen de box, ook als je maar een deel ervan op het scherm ziet.
3. Open de LAZ als enige scan. Kies bij **Weergave → Punten in beeld** een waarde boven de tien miljoen die ook minstens gelijk is aan het aantal punten in de uitsnede. Bevat de uitsnede meer dan 100 miljoen punten, exporteer dan een kleinere box.
4. Kies zo nodig **Index → Index bouwen** en druk op **F** voor **Alles tonen**. Selecteer de scan zodra het laden klaar is. Staat de hele uitsnede in beeld, zonder bewerkingen of verborgen klassen, dan kun je bij **Eigenschappen → Algemeen** controleren of **In beeld** gelijk is aan **Bronpunten**. Dan zijn alle punten van de uitsnede geladen.

Bij LAS en LAZ toont **Eigenschappen → LAS-coördinatenraster** de schaal en offset voor X, Y en Z uit het bronbestand. De broncoördinaat is de opgeslagen gehele waarde maal de schaal, plus de offset. Onder **Actieve transformatie** zie je per as de actuele schaalfactor en hoeveel het midden van de begrenzing is verschoven, ook bij verplaatsingen kleiner dan 1 mm. Als je de laag verplaatst of schaalt en als LAS of LAZ exporteert, worden de bewerkte coördinaten afgerond op het bronraster. Op een raster van 1 mm verdwijnt zo een verschuiving van 0,4 mm langs één as. Binair PLY bewaart de bewerkte XYZ-coördinaten met dubbele precisie. Bewaar het LAS- of LAZ-bronbestand als je ook de meetvelden en het coördinatenstelsel nodig hebt.

### Een project opslaan en openen

1. Kies **Bestand → Project opslaan** of druk op **Ctrl+S**. Zet het bestand (`.ifcx`) in de map van je scans, of in een map daarboven.
2. In het project staan de open scans met hun plaats en zichtbaarheid, de verborgen classificatiecodes, de opgeslagen views met notities, de tekeningen, de bladen, de snedebox en de meting. De punten blijven in de scanbestanden. Verplaats of deel daarom altijd de hele map.
3. Open het project net als een scan: met **Puntenwolk importeren**, door het op het venster te slepen of via de opdrachtregel. Met de Windows-installer, de macOS-app of het Linux-desktoppakket kun je ook op het project rechtsklikken en **Openen met → Open Pointcloud Studio** kiezen. Studio vergelijkt eerst elke scan met het controlegetal in het project. Ontbreekt een scan of is hij gewijzigd, dan gaat het project niet open en noemt de melding de scan.

Studio gebruikt één klassefilter voor alle scans in het project. Hebben scans in een ander programma verschillende klassefilters gekregen, dan meldt Studio bij welke scan het filter afwijkt en stopt het openen.

Je kunt ook halverwege een afstands- of oppervlaktemeting opslaan. Open het project opnieuw en klik op het volgende punt om verder te meten.

De scans van het project komen in de plaats van de scans die open staan. Heb je nog niet-opgeslagen wijzigingen, dan zegt Studio dat eerst.

Verwijderde punten passen niet in een project. Exporteer de scan dan zonder die punten of maak het verwijderen ongedaan. Heeft een scan fotokleuren, gevonden vlakken of een zelfgemaakte mesh, dan noemt Studio die bewerkingen en blokkeert het opslaan en het openen van een ander project. Exporteer eerst wat je wilt bewaren voordat je de bewerkingen uit de werkruimte verwijdert.

Heeft een collega het bestand intussen gewijzigd, dan blijven beide wijzigingen bewaard. Open het project opnieuw om die van je collega te zien. Hebben jullie hetzelfde gewijzigd, dan schrijft Studio niets en noemt het die plek. Wat andere software in het bestand bewaart, blijft staan.

Bij **Bestand → Werkruimte** zie je welk project open is en welke versie van het OpenAEC-schema het gebruikt.

### Een uitsnede van een online COPC-scan openen

Kies **Bestand → Online COPC openen…**, plak de HTTP(S)-URL en voer `xmin,ymin,xmax,ymax` in het coördinatenstelsel van de bron in. Kies **Uitsnede opslaan en openen…** en geef een nieuwe `.laz`-bestandsnaam op. Studio haalt met PDAL op het zoekpad de uitsnede op en opent het opgeslagen bestand als laag.

Met PDAL kun je een rechthoek op volle puntdichtheid ophalen uit een online COPC-scan. De server moet HTTP-bytebereiken ondersteunen. PDAL schrijft de punten naar een lokaal LAZ-bestand dat je in Studio kunt openen. [PDAL COPC-lezer](https://pdal.io/en/stable/stages/readers.copc.html)

```sh
pdal translate https://s3.amazonaws.com/hobu-lidar/autzen-classified.copc.laz autzen-window.laz --reader=readers.copc --readers.copc.bounds="([637200,637300],[851150,851250])" --writers.las.forward=all --writers.las.extra_dims=all
open-pointcloud-studio autzen-window.laz
```

Dit voorbeeld haalt 5.197 punten op uit een vlak van 100 × 100 voet in de openbare Autzen-scan in Oregon. Vul voor een eigen scan de URL en de grenzen in het coördinatenstelsel van de bron in. In de terminalopdracht bevat het eerste paar de kleinste en grootste X, het tweede de kleinste en grootste Y. Alle hoogtes tellen mee.

**De oorspronkelijke Extra Bytes-veldtypen behouden.** Plak de link naar de AHN6-brontegel hieronder in het COPC-formulier en vul de grenzen `208440,474985,208450,474995` in (meters). PDAL 2.10.2 behield alle 2.715 punten in die uitsnede en hun meetwaarden. PDAL schreef de geschaalde 16-bits velden `Amplitude` en `Reflectance` als 64-bits kommagetallen. Daardoor groeide elk puntrecord van 42 naar 54 bytes. Download de brontegel en exporteer een doorsnede met Studio als je de oorspronkelijke veldtypen nodig hebt. [AHN6-brontegel, 354 MB](<https://fsn1.your-objectstorage.com/hwh-ahn/AHN6/01_LAZ/AHN6_2025_C_208000_474000.COPC.LAZ>)

```sh
open-pointcloud-studio --section AHN6_2025_C_208000_474000.COPC.LAZ 208440,474985,-50,208450,474995,300 ahn6-window.laz
```

Deze doorsnede beslaat hetzelfde XY-vlak en het volledige hoogtebereik van de tegel. De resulterende LAZ behoudt de puntrecords van 42 bytes, het coördinatenraster en de projectiegegevens.

### Een Studio-export delen als COPC

Exporteer je selectie uit Studio als LAS of LAZ. Met PDAL maak je er een COPC-bestand van voor viewers die via HTTP delen van een scan ophalen. Vervang `survey.laz` in het voorbeeld door je eigen exportbestand. [COPC schrijven met PDAL](https://pdal.io/en/stable/stages/writers.copc.html)

```sh
pdal translate survey.laz survey.copc.laz --writer=writers.copc --writers.copc.forward=all --writers.copc.extra_dims=all
pdal info --stats --dimensions=X,Y,Z survey.laz
pdal info --driver readers.copc --stats --dimensions=X,Y,Z survey.copc.laz
```

Vergelijk voor elke as het aantal punten, het minimum en het maximum in beide rapporten. Bewaar de oorspronkelijke export als je de originele veldtypen nodig hebt. Zo schreef PDAL 2.10.2 de geschaalde 16-bits AHN6-velden `Amplitude` en `Reflectance` als 64-bits kommagetallen. Alle meetwaarden kwamen in de geteste export overeen. Zet het COPC-bestand voor online gebruik op een server die HTTP-bytebereiken ondersteunt.

## 3. Punten selecteren en meten

Klik op een punt om het te selecteren of sleep een rechthoek rond een gebied. De groep SELECTIE heeft **Selecteer** (punt kiezen), **Vak selecteren**, **Selectie wissen**, **Geselecteerde punten verwijderen** en **Selectie exporteren**. **Rechtsklik** in de 3D-weergave opent het contextmenu. **Escape** verlaat het actieve gereedschap en heft ook de selectie op. **Delete** verbergt geselecteerde punten; **Ctrl+Z** en **Ctrl+Y** maken de laatste verwijdering of fotokleuring ongedaan of herhalen die.

Kies **Afstand** in de groep METEN en klik twee punten in de 3D-weergave; de meting eindigt bij het tweede punt. **Oppervlakte** meet een vlak: klik de hoekpunten en rond af met **Enter** of met een klik op het eerste punt. **Backspace** verwijdert het laatste meetpunt. De resultaten verschijnen onder **Meten** in **Eigenschappen**, waar ook dezelfde twee knoppen staan.

![Een selectie van 765.312 punten op het dak van het huis, oranje gemarkeerd, en een verticale afstandsmeting van 5,600 m langs de hoek van de voorgevel; onder Meten in de eigenschappen staan de lengte, de horizontale lengte en het hoogteverschil](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/selectie.png)

## 4. Snedebox en 2D-tekening

Klik **Snedebox** en verschuif de vlakken in de 3D-weergave of vul de XYZ-grenzen in onder **Snedebox** in **Eigenschappen**. De box kan ook worden gedraaid. Zo beperk je het zichtbare gebied en de invoer voor een mesh of tekening. Voor een plattegrond leg je het bovenvlak op de gewenste snijhoogte; voor een verticale doorsnede kies je het betreffende zijvlak.

![Een snedebox rond het huis met de handgrepen op de vlakken; buiten de box zijn de rest van de tuin, de bomen en de straat weggesneden, en de box is bewaard als de view Voortuin, die als tabblad open is](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/snedebox.png)

Klik **2D snede** in de groep TEKENING om een **Snedetekening** van de snedebox te maken. Kies het **Aanzicht**, stel de **Plakdikte (m)** in, controleer het **Voorbeeld** en exporteer als **DXF** of **DWG** met **Tekening exporteren…**. Een **Gevulde snede** geeft wanden, kolommen en vloeren als gevulde gebieden weer. **Rechte CAD-lijnen** voegt bovendien gesloten, bewerkbare lijnen langs de snede toe, op een eigen laag, met een instelbare **Lijnafwijking (m)** en **Minimumlijn (m)**. Een voorbeeld van een plattegrond: bovenvlak op 1,10 m, plakdikte 0,10 m; de tekening gebruikt dan de punten tussen 1,00 en 1,10 m. De tekening opent ook als tabblad in de app.

Een plattegrond, aanzicht of doorsnede van het hele model maak je met **2D-plattegrond / aanzicht / doorsnede maken…**, een pictogram op de band van VIEWS in de projectbrowser.

![De doorsnede Doorsnede A dwars door het huis als eigen tabblad: het profiel van gevels en zadeldak op het maaiveld, met rechte CAD-lijnen in blauw; de eigenschappen tonen de tekeningweergave, de aantekeningen en de lagen van de tekening](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/doorsnede-2d.png)

## 5. Mesh en oppervlakken

Klik **Mesh** in de groep OPPERVLAK en kies de methode die bij je scan past: **Gesloten mesh** voor een gesloten gebied, **Terreinmesh** voor maaiveld, **3D-oppervlak** voor een open oppervlak of **Vlakken** om onder meer wanden, vloeren en cilindrische elementen te herkennen. De knoppen **Gesloten**, **Terrein**, **3D mesh** en **Vlakken** naast **Mesh** openen dezelfde kaart met die methode gekozen. Beperk de berekening zo nodig met de snedebox, stel de opties in of kies **Aanbevolen gebruiken**, en klik **Uitvoeren**.

Een taak loopt door als je de kaart sluit: de knop **Mesh** blijft dan gemarkeerd en opent de kaart weer op de stap **Uitvoeren**. De strook boven het model toont de stap van een gesloten mesh of een vlakkenherkenning; **Eigenschappen** toont de voortgang van een terreinmesh of 3D-oppervlak. Controleer het resultaat en sla een mesh op met **Mesh exporteren…** als OBJ, PLY, STL, GLB, DXF, DWG of IFC. Kies voor binair glTF een bestandsnaam die eindigt op `.glb`, bijvoorbeeld `kamer.glb`. **Oppervlak textureren…** schrijft een mesh met kleuren als OBJ met een MTL-bestand en PNG-textuurpagina's.

**Herkende vlakken na het verwijderen van punten.** Zie je **Vlakken (verouderd)** in het projectpaneel, dan bewaart **Vlakken exporteren…** de vorige detectie. Kies **Vlakken → Opnieuw uitvoeren** en wacht tot de berekening klaar is om de vlakken uit de overgebleven punten te exporteren. Bij export van een verouderde detectie bevatten OBJ en IFC een opmerking. Controleer bij JSON, DXF en DWG de melding in het projectpaneel voordat je het bestand deelt.

**Terreinmesh na het verwijderen van punten.** Met **Mesh exporteren…** sla je de terreinmesh op die al bij de scan hoort. Kies na een verwijdering **Terreinmesh → Opnieuw uitvoeren** om de mesh uit de overgebleven punten te berekenen.

Wil je de afstand tot het terrein meten? Sla de overgebleven punten via **Bestand → Volledige resolutie exporteren…** op als `bewerkt.las`. Met deze twee opdrachten maak en controleer je de terreinmesh in hetzelfde coördinatenstelsel als die scan.

```sh
open-pointcloud-studio --mesh bewerkt.las terrein.obj
open-pointcloud-studio --mesh-deviation bewerkt.las terrein.obj
```

Het JSON-rapport geeft het aantal gemeten scanpunten (`samples`) en de gemiddelde, 95e-percentiel- en maximale afstand tot de dichtstbijzijnde driehoek, in de eenheid van de scan. Ook punten op bomen of gebouwen tellen mee als die nog in de scan zitten.

Open een geëxporteerde GLB in Blender 5.3 via **File → Import → glTF 2.0**. Kies in de instellingen van de weergave **Solid** bij het kleurtype **Attribute** om de oorspronkelijke vertexkleuren te zien.

Open een GLB direct via **Openen** in de native app of sleep het bestand naar het venster. Studio leest de driehoeksmeshes uit de standaardscène, past de knooptransformaties toe en zet de verticale Y-as om naar de Z-as van Studio. Een Studio-GLB komt zo op zijn oorspronkelijke landmeetkundige positie terug. Vertexkleuren, normalen en de basiskleur van het materiaal worden ondersteund. De geometrie moet in de GLB zitten. Texturen en het afspelen van animaties vallen buiten het bereik van deze importfunctie.

![De kaart Puntenwolk meshen op de stap Methode met de vier methoden Gesloten mesh, Terreinmesh, 3D-oppervlak en Vlakken, en daaronder waar het op werkt: de actieve scan rooms.e57, de snedebox en de selectie](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/mesh-methoden.png)

De resolutie, puntdichtheid en ruis bepalen de kwaliteit en rekentijd. **Vlakken** levert herkende geometrie; het is een andere uitkomst dan een doorlopend driehoeksmesh. [De uitgebreide gids](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/blob/main/docs/guide.md#mesh-pointcloud) beschrijft de grenzen van de methoden.

## 6. E57-foto's, stations en weergaven

Een E57 kan scannerstations en foto's bevatten. Zet **Scanposities** aan onder **Weergave** en klik op een stationbol om de scan vanaf die plaats te bekijken; klik op een ander station om erheen te gaan. Met **W/A/S/D** en **Q/E** kun je in die stand bewegen; **Escape** brengt je terug. Panoramafoto's en foto's langs een traject verschijnen op hun opnamestandpunt.

Een E57-foto opent in een eigen tabblad; de camera van het 3D-model blijft bewaard. Met **Naast 3D tonen** zie je de foto en het model tegelijk. Versleep de scheidingslijn, of kies **Onder elkaar** of **Naast elkaar**. De modelhelft heeft een eigen draaibeweging, pan, zoom en kijkkubus. De indeling blijft na een herstart bewaard. Met **Kleur uit foto's** in **Eigenschappen** kun je punten op basis van de bijbehorende E57-foto's inkleuren; controleer vooraf de **Grootste afstand (m)**.

Wil je de foto op een tweede scherm bekijken? Sleep het fototabblad buiten het hoofdvenster en verplaats het nieuwe venster naar dat scherm. Sluit het fotovenster om het weer in het hoofdvenster te plaatsen. Wil je het op Linux/X11 of Windows los houden, laat het fotovenster dan open en sluit het hoofdvenster. Start Studio opnieuw zonder een bestand te openen en laat de scan op het opgeslagen pad staan. Studio herstelt het fotovenster op het opgeslagen scherm als dat beschikbaar is. Ontbreekt het scherm of is de plaatsing onbekend, dan verschijnt het fotopaneel weer in het hoofdvenster.

![De panoramafoto van scannerstation 2 in een eigen tabblad, Station 2, rechts van het tabblad 3D-model, met Foto 2 van 2, de schuif Foto en de knop Naast 3D tonen rechtsboven; de foto kijkt door de open deur naar de andere kamer, en de eigenschappen tonen onder Scanposities 2 stations en onder Foto's 2 panorama's](https://raw.githubusercontent.com/OpenAEC-Foundation/open-pointcloud-studio/main/docs/wiki/images/stations-foto.png)

Typ in de projectbrowser onder VIEWS een naam en kies **View opslaan**. Een view bewaart de camera, de snedebox en de kleurmodus, en opent later in een eigen tabblad. Onder **BLADEN** stel je views en tekeningen samen op een blad, dat je als PDF exporteert. Opgeslagen views met notities kunnen als **BCF** worden geëxporteerd, via **Bestand → Alle exportopties… → Views als BCF…**.

## 7. Export en sneltoetsen

Het menu **Bestand** heeft vijf directe exports van de actieve scan: **Volledige resolutie exporteren…**, **Geselecteerde punten exporteren…**, **Snedebox exporteren…**, **Snedetekening exporteren…** en **Elk N-de punt exporteren…**. **Bestand → Alle exportopties…** toont alle exports, ook meshes, vlakken en BCF. Kies daar het **Formaat**: onder andere LAS, LAZ, E57, PLY, XYZ, PTS en CSV. Met **Behoud 1 op** schrijft **Elk N-de punt** bijvoorbeeld elk tiende punt. Kijk vóór een export welke scan actief is en welke punten zijn geselecteerd of verborgen. De bronbestanden worden niet overschreven door verbergen, uitdunnen of verplaatsen in de geopende sessie.

| Invoer | Actie |
| --- | --- |
| Muiswiel | Zoom bij de aanwijzer |
| Middel- of rechtersleep | Pan |
| Alt + linkersleep of Shift + middelsleep | Draai de camera |
| F | Toon het hele model |
| Linkerklik of linkersleep | Selecteer punt of rechthoek |
| Delete | Verberg geselecteerde punten |
| Enter | Rond een oppervlaktemeting af; plaats een notitie |
| Backspace | Verwijder het laatste meetpunt |
| Escape | Sluit een open paneel, dialoog of kaart; verlaat anders het gereedschap en hef de selectie op |
| Ctrl+Z / Ctrl+Y | Ongedaan maken / opnieuw |
| Ctrl+S / Ctrl+Shift+S | Project opslaan / opslaan als nieuw bestand |
| Ctrl+Tab | Volgend tabblad |

Op macOS gebruik je **Command** in plaats van **Ctrl**, behalve voor het wisselen van tabbladen.

Meer details staan in de [uitgebreide gebruikersgids](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/blob/main/docs/guide.md), de [README](https://github.com/OpenAEC-Foundation/open-pointcloud-studio#readme) en de [API/MCP-documentatie](https://github.com/OpenAEC-Foundation/open-pointcloud-studio/blob/main/native/API.md).
