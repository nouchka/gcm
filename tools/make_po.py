#!/usr/bin/env python3
"""Writes po/<lang>.po for every language from po/gcm.pot, using the table
TRANSLATIONS below. Columns: fr, de, it, ko, pl, pt_BR, ru.

Run after changing messages in the source (then tools/extract_messages.py).
Every translation must keep the {placeholders} of its message; this is
checked here.
"""
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
LANGS = ["fr", "de", "it", "ko", "pl", "pt_BR", "ru"]

# msgid: translations in the order of LANGS
TRANSLATIONS = {
    "No open connections": ["Aucune connexion ouverte", "Keine offene Verbindung", "Nessuna connessione aperta", "열린 연결이 없습니다", "Brak otwartych połączeń", "Nenhuma conexão aberta", "Нет открытых подключений"],
    "Cluster": ["Cluster", "Cluster", "Cluster", "클러스터", "Klaster", "Cluster", "Кластер"],
    "All": ["Tout", "Alle", "Tutti", "모두", "Wszystkie", "Todos", "Все"],
    "None": ["Aucun", "Keine", "Nessuno", "없음", "Żadne", "Nenhum", "Нет"],
    "Invert": ["Inverser", "Umkehren", "Inverti", "반전", "Odwróć", "Inverter", "Инвертировать"],
    "Type a command, Enter sends it to the ticked sessions": ["Saisissez une commande : Entrée l'envoie aux sessions cochées", "Befehl eingeben, Enter sendet ihn an die markierten Sitzungen", "Digita un comando: Invio lo invia alle sessioni selezionate", "명령을 입력하세요. Enter를 누르면 선택한 세션으로 보냅니다", "Wpisz polecenie, Enter wyśle je do zaznaczonych sesji", "Digite um comando; Enter envia para as sessões marcadas", "Введите команду, Enter отправит её в отмеченные сеансы"],
    "The password protects the file; it is not stored.": ["Le mot de passe protège le fichier ; il n'est pas enregistré.", "Das Passwort schützt die Datei; es wird nicht gespeichert.", "La password protegge il file; non viene memorizzata.", "비밀번호는 파일을 보호하며 저장되지 않습니다.", "Hasło chroni plik; nie jest zapisywane.", "A senha protege o arquivo; ela não é armazenada.", "Пароль защищает файл; он не сохраняется."],
    "Cancel": ["Annuler", "Abbrechen", "Annulla", "취소", "Anuluj", "Cancelar", "Отмена"],
    "Export connections": ["Exporter les connexions", "Verbindungen exportieren", "Esporta connessioni", "연결 내보내기", "Eksportuj połączenia", "Exportar conexões", "Экспорт подключений"],
    "Export": ["Exporter", "Exportieren", "Esporta", "내보내기", "Eksportuj", "Exportar", "Экспорт"],
    "A password is required": ["Un mot de passe est requis", "Ein Passwort ist erforderlich", "È richiesta una password", "비밀번호가 필요합니다", "Wymagane jest hasło", "Uma senha é obrigatória", "Требуется пароль"],
    "Connections exported": ["Connexions exportées", "Verbindungen exportiert", "Connessioni esportate", "연결을 내보냈습니다", "Połączenia wyeksportowano", "Conexões exportadas", "Подключения экспортированы"],
    "Export failed: {error}": ["Échec de l'export : {error}", "Export fehlgeschlagen: {error}", "Esportazione non riuscita: {error}", "내보내기 실패: {error}", "Eksport nie powiódł się: {error}", "Falha na exportação: {error}", "Ошибка экспорта: {error}"],
    "Import connections": ["Importer les connexions", "Verbindungen importieren", "Importa connessioni", "연결 가져오기", "Importuj połączenia", "Importar conexões", "Импорт подключений"],
    "Cannot read the file": ["Impossible de lire le fichier", "Datei kann nicht gelesen werden", "Impossibile leggere il file", "파일을 읽을 수 없습니다", "Nie można odczytać pliku", "Não foi possível ler o arquivo", "Не удалось прочитать файл"],
    "Import": ["Importer", "Importieren", "Importa", "가져오기", "Importuj", "Importar", "Импорт"],
    "Wrong password for this file": ["Mot de passe incorrect pour ce fichier", "Falsches Passwort für diese Datei", "Password errata per questo file", "이 파일의 비밀번호가 올바르지 않습니다", "Nieprawidłowe hasło do tego pliku", "Senha incorreta para este arquivo", "Неверный пароль для этого файла"],
    "Replace the connection list?": ["Remplacer la liste des connexions ?", "Verbindungsliste ersetzen?", "Sostituire l'elenco delle connessioni?", "연결 목록을 바꿀까요?", "Zastąpić listę połączeń?", "Substituir a lista de conexões?", "Заменить список подключений?"],
    "The {count} imported connection(s) will replace the current list.": ["Les {count} connexion(s) importée(s) remplaceront la liste actuelle.", "Die {count} importierte(n) Verbindung(en) ersetzen die aktuelle Liste.", "Le {count} connessioni importate sostituiranno l'elenco attuale.", "가져온 연결 {count}개로 현재 목록을 대체합니다.", "{count} zaimportowane połączenia zastąpią obecną listę.", "As {count} conexões importadas substituirão a lista atual.", "Импортированные подключения ({count}) заменят текущий список."],
    "Replace": ["Remplacer", "Ersetzen", "Sostituisci", "바꾸기", "Zastąp", "Substituir", "Заменить"],
    "Connections imported": ["Connexions importées", "Verbindungen importiert", "Connessioni importate", "연결을 가져왔습니다", "Połączenia zaimportowano", "Conexões importadas", "Подключения импортированы"],
    "Could not save: {error}": ["Enregistrement impossible : {error}", "Speichern fehlgeschlagen: {error}", "Impossibile salvare: {error}", "저장할 수 없습니다: {error}", "Nie można zapisać: {error}", "Não foi possível salvar: {error}", "Не удалось сохранить: {error}"],
    "Edit connection": ["Modifier la connexion", "Verbindung bearbeiten", "Modifica connessione", "연결 편집", "Edytuj połączenie", "Editar conexão", "Изменить подключение"],
    "New connection": ["Nouvelle connexion", "Neue Verbindung", "Nuova connessione", "새 연결", "Nowe połączenie", "Nova conexão", "Новое подключение"],
    "Group": ["Groupe", "Gruppe", "Gruppo", "그룹", "Grupa", "Grupo", "Группа"],
    "Name": ["Nom", "Name", "Nome", "이름", "Nazwa", "Nome", "Имя"],
    "Description": ["Description", "Beschreibung", "Descrizione", "설명", "Opis", "Descrição", "Описание"],
    "Host": ["Hôte", "Host", "Host", "호스트", "Host", "Host", "Хост"],
    "Port": ["Port", "Port", "Porta", "포트", "Port", "Porta", "Порт"],
    "Type": ["Type", "Typ", "Tipo", "유형", "Typ", "Tipo", "Тип"],
    "User": ["Utilisateur", "Benutzer", "Utente", "사용자", "Użytkownik", "Usuário", "Пользователь"],
    "Password": ["Mot de passe", "Passwort", "Password", "비밀번호", "Hasło", "Senha", "Пароль"],
    "Private key file": ["Fichier de clé privée", "Private-Key-Datei", "File della chiave privata", "개인 키 파일", "Plik klucza prywatnego", "Arquivo de chave privada", "Файл закрытого ключа"],
    "Tunnels (comma separated)": ["Tunnels (séparés par des virgules)", "Tunnel (durch Kommas getrennt)", "Tunnel (separati da virgole)", "터널 (쉼표로 구분)", "Tunele (oddzielone przecinkami)", "Túneis (separados por vírgulas)", "Туннели (через запятую)"],
    "Keep-alive (seconds)": ["Keep-alive (secondes)", "Keep-Alive (Sekunden)", "Keep-alive (secondi)", "Keep-alive (초)", "Keep-alive (sekundy)", "Keep-alive (segundos)", "Keep-alive (секунды)"],
    "X11 forwarding": ["Redirection X11", "X11-Weiterleitung", "Inoltro X11", "X11 전달", "Przekazywanie X11", "Encaminhamento X11", "Перенаправление X11"],
    "Agent forwarding": ["Redirection d'agent", "Agent-Weiterleitung", "Inoltro dell'agente", "에이전트 전달", "Przekazywanie agenta", "Encaminhamento do agente", "Перенаправление агента"],
    "Compression": ["Compression", "Komprimierung", "Compressione", "압축", "Kompresja", "Compressão", "Сжатие"],
    "Log session to file": ["Journaliser la session dans un fichier", "Sitzung in Datei protokollieren", "Registra la sessione su file", "세션을 파일에 기록", "Zapisuj sesję do pliku", "Registrar a sessão em arquivo", "Записывать сеанс в файл"],
    "Connection": ["Connexion", "Verbindung", "Connessione", "연결", "Połączenie", "Conexão", "Подключение"],
    "Server": ["Serveur", "Server", "Server", "서버", "Serwer", "Servidor", "Сервер"],
    "Authentication": ["Authentification", "Authentifizierung", "Autenticazione", "인증", "Uwierzytelnianie", "Autenticação", "Аутентификация"],
    "Options": ["Options", "Optionen", "Opzioni", "옵션", "Opcje", "Opções", "Параметры"],
    "Commands after login": ["Commandes après connexion", "Befehle nach der Anmeldung", "Comandi dopo l'accesso", "로그인 후 명령", "Polecenia po zalogowaniu", "Comandos após o login", "Команды после входа"],
    "Sent one batch at a time, 3 seconds after connecting. ##D=<ms> pauses.": ["Envoyées par lots, 3 secondes après la connexion. ##D=<ms> marque une pause.", "Werden in Stapeln gesendet, 3 Sekunden nach dem Verbinden. ##D=<ms> legt eine Pause ein.", "Inviati a blocchi, 3 secondi dopo la connessione. ##D=<ms> mette in pausa.", "연결 3초 후 한 번에 한 묶음씩 보냅니다. ##D=<ms>는 일시 정지합니다.", "Wysyłane partiami, 3 sekundy po połączeniu. ##D=<ms> wstrzymuje.", "Enviados em lotes, 3 segundos após conectar. ##D=<ms> faz uma pausa.", "Отправляются пакетами через 3 секунды после подключения. ##D=<ms> — пауза."],
    "Save": ["Enregistrer", "Speichern", "Salva", "저장", "Zapisz", "Salvar", "Сохранить"],
    "Connection updated": ["Connexion modifiée", "Verbindung aktualisiert", "Connessione aggiornata", "연결을 수정했습니다", "Połączenie zaktualizowane", "Conexão atualizada", "Подключение обновлено"],
    "Connection added": ["Connexion ajoutée", "Verbindung hinzugefügt", "Connessione aggiunta", "연결을 추가했습니다", "Połączenie dodane", "Conexão adicionada", "Подключение добавлено"],
    "Could not save the configuration: {error}": ["Enregistrement de la configuration impossible : {error}", "Konfiguration konnte nicht gespeichert werden: {error}", "Impossibile salvare la configurazione: {error}", "설정을 저장할 수 없습니다: {error}", "Nie można zapisać konfiguracji: {error}", "Não foi possível salvar a configuração: {error}", "Не удалось сохранить настройки: {error}"],
    "No connections yet": ["Aucune connexion pour l'instant", "Noch keine Verbindungen", "Ancora nessuna connessione", "아직 연결이 없습니다", "Brak połączeń", "Nenhuma conexão ainda", "Пока нет подключений"],
    "Use the + button to add a connection.": ["Utilisez le bouton + pour ajouter une connexion.", "Mit der Schaltfläche + eine Verbindung hinzufügen.", "Usa il pulsante + per aggiungere una connessione.", "+ 버튼을 눌러 연결을 추가하세요.", "Użyj przycisku +, aby dodać połączenie.", "Use o botão + para adicionar uma conexão.", "Нажмите кнопку +, чтобы добавить подключение."],
    "Connect": ["Se connecter", "Verbinden", "Connetti", "연결", "Połącz", "Conectar", "Подключить"],
    "Reconnect the selected tab (Ctrl+N)": ["Reconnecter l'onglet sélectionné (Ctrl+N)", "Ausgewählten Tab neu verbinden (Strg+N)", "Riconnetti la scheda selezionata (Ctrl+N)", "선택한 탭 다시 연결 (Ctrl+N)", "Połącz ponownie wybraną kartę (Ctrl+N)", "Reconectar a aba selecionada (Ctrl+N)", "Переподключить выбранную вкладку (Ctrl+N)"],
    "Cluster: send input to several sessions": ["Cluster : envoyer la saisie à plusieurs sessions", "Cluster: Eingabe an mehrere Sitzungen senden", "Cluster: invia l'input a più sessioni", "클러스터: 여러 세션에 입력 보내기", "Klaster: wysyłaj dane do wielu sesji", "Cluster: enviar entrada para várias sessões", "Кластер: отправка ввода в несколько сеансов"],
    "Reconnecting…": ["Reconnexion…", "Verbindung wird wiederhergestellt…", "Riconnessione…", "다시 연결 중…", "Ponowne łączenie…", "Reconectando…", "Переподключение…"],
    "Connecting…": ["Connexion…", "Verbindung wird hergestellt…", "Connessione…", "연결 중…", "Łączenie…", "Conectando…", "Подключение…"],
    "Duplicate connection or group": ["Dupliquer la connexion ou le groupe", "Verbindung oder Gruppe duplizieren", "Duplica connessione o gruppo", "연결 또는 그룹 복제", "Duplikuj połączenie lub grupę", "Duplicar conexão ou grupo", "Дублировать подключение или группу"],
    "Group “{name}”": ["Groupe « {name} »", "Gruppe „{name}“", "Gruppo «{name}»", "그룹 “{name}”", "Grupa „{name}”", "Grupo “{name}”", "Группа «{name}»"],
    "Custom colors for this group": ["Couleurs personnalisées pour ce groupe", "Eigene Farben für diese Gruppe", "Colori personalizzati per questo gruppo", "이 그룹의 사용자 지정 색상", "Własne kolory dla tej grupy", "Cores personalizadas para este grupo", "Свои цвета для этой группы"],
    "Used by the connections of the group and of its subgroups that have no colors of their own. Apply to new tabs.": ["Utilisées par les connexions du groupe et de ses sous-groupes qui n'ont pas de couleurs propres. Valables pour les nouveaux onglets.", "Gilt für die Verbindungen der Gruppe und ihrer Untergruppen ohne eigene Farben. Wirkt auf neue Tabs.", "Usati dalle connessioni del gruppo e dei suoi sottogruppi senza colori propri. Valgono per le nuove schede.", "자체 색상이 없는 그룹 및 하위 그룹의 연결에서 사용됩니다. 새 탭에 적용됩니다.", "Używane przez połączenia grupy i jej podgrup bez własnych kolorów. Działa w nowych kartach.", "Usadas pelas conexões do grupo e de seus subgrupos sem cores próprias. Valem para novas abas.", "Используются подключениями группы и подгрупп без собственных цветов. Действуют для новых вкладок."],
    "Variables: one NAME=value per line. Write ${NAME} in the address, user, port, key, tunnels or commands of a connection of the group or of its subgroups; a subgroup's value wins.": ["Variables : une NOM=valeur par ligne. Écrivez ${NOM} dans l'adresse, l'utilisateur, le port, la clé, les tunnels ou les commandes d'une connexion du groupe ou de ses sous-groupes ; la valeur d'un sous-groupe l'emporte.", "Variablen: eine NAME=Wert pro Zeile. Schreiben Sie ${NAME} in Adresse, Benutzer, Port, Schlüssel, Tunnel oder Befehle einer Verbindung der Gruppe oder ihrer Untergruppen; der Wert einer Untergruppe hat Vorrang.", "Variabili: una NOME=valore per riga. Scrivi ${NOME} nell'indirizzo, utente, porta, chiave, tunnel o comandi di una connessione del gruppo o dei suoi sottogruppi; il valore di un sottogruppo prevale.", "변수: 줄마다 NAME=값 하나. 그룹 또는 하위 그룹 연결의 주소, 사용자, 포트, 키, 터널, 명령에 ${NAME}을 쓰세요. 하위 그룹의 값이 우선합니다.", "Zmienne: jedna NAZWA=wartość w wierszu. Wpisz ${NAZWA} w adresie, użytkowniku, porcie, kluczu, tunelach lub poleceniach połączenia grupy albo jej podgrup; wartość podgrupy ma pierwszeństwo.", "Variáveis: uma NOME=valor por linha. Escreva ${NOME} no endereço, usuário, porta, chave, túneis ou comandos de uma conexão do grupo ou de seus subgrupos; o valor de um subgrupo prevalece.", "Переменные: одна ИМЯ=значение в строке. Пишите ${ИМЯ} в адресе, пользователе, порте, ключе, туннелях или командах подключения группы или её подгрупп; значение подгруппы важнее."],
    "Not a valid variable: {line}": ["Variable invalide : {line}", "Ungültige Variable: {line}", "Variabile non valida: {line}", "잘못된 변수: {line}", "Nieprawidłowa zmienna: {line}", "Variável inválida: {line}", "Недопустимая переменная: {line}"],
    "Group settings saved": ["Réglages du groupe enregistrés", "Gruppeneinstellungen gespeichert", "Impostazioni del gruppo salvate", "그룹 설정을 저장했습니다", "Zapisano ustawienia grupy", "Configurações do grupo salvas", "Настройки группы сохранены"],
    "Group settings…": ["Réglages du groupe…", "Gruppeneinstellungen…", "Impostazioni del gruppo…", "그룹 설정…", "Ustawienia grupy…", "Configurações do grupo…", "Настройки группы…"],
    "Delete connection or group": ["Supprimer la connexion ou le groupe", "Verbindung oder Gruppe löschen", "Elimina connessione o gruppo", "연결 또는 그룹 삭제", "Usuń połączenie lub grupę", "Excluir conexão ou grupo", "Удалить подключение или группу"],
    "Delete group?": ["Supprimer le groupe ?", "Gruppe löschen?", "Eliminare il gruppo?", "그룹을 삭제할까요?", "Usunąć grupę?", "Excluir o grupo?", "Удалить группу?"],
    "The group “{name}” and its {count} connection(s) will be removed from the configuration.": ["Le groupe « {name} » et ses {count} connexion(s) seront retirés de la configuration.", "Die Gruppe „{name}“ und ihre {count} Verbindung(en) werden aus der Konfiguration entfernt.", "Il gruppo «{name}» e le sue {count} connessione/i verranno rimossi dalla configurazione.", "그룹 “{name}”과(와) 연결 {count}개가 설정에서 제거됩니다.", "Grupa „{name}” i jej połączenia ({count}) zostaną usunięte z konfiguracji.", "O grupo “{name}” e suas {count} conexão(ões) serão removidos da configuração.", "Группа «{name}» и её подключения ({count}) будут удалены из настроек."],
    "Duplicate": ["Dupliquer", "Duplizieren", "Duplica", "복제", "Duplikuj", "Duplicar", "Дублировать"],
    "Group name": ["Nom du groupe", "Gruppenname", "Nome del gruppo", "그룹 이름", "Nazwa grupy", "Nome do grupo", "Имя группы"],
    "The group name cannot be empty or contain “/”.": ["Le nom du groupe ne peut pas être vide ni contenir « / ».", "Der Gruppenname darf nicht leer sein und kein „/“ enthalten.", "Il nome del gruppo non può essere vuoto né contenere «/».", "그룹 이름은 비어 있거나 “/”를 포함할 수 없습니다.", "Nazwa grupy nie może być pusta ani zawierać „/”.", "O nome do grupo não pode ser vazio nem conter “/”.", "Имя группы не может быть пустым или содержать «/»."],
    "Open a local terminal (Ctrl+Shift+T)": ["Ouvrir un terminal local (Ctrl+Maj+T)", "Lokales Terminal öffnen (Strg+Umschalt+T)", "Apri un terminale locale (Ctrl+Maiusc+T)", "로컬 터미널 열기 (Ctrl+Shift+T)", "Otwórz terminal lokalny (Ctrl+Shift+T)", "Abrir um terminal local (Ctrl+Shift+T)", "Открыть локальный терминал (Ctrl+Shift+T)"],
    "Local terminal": ["Terminal local", "Lokales Terminal", "Terminale locale", "로컬 터미널", "Terminal lokalny", "Terminal local", "Локальный терминал"],
    "Opening {count} connections…": ["Ouverture de {count} connexions…", "{count} Verbindungen werden geöffnet…", "Apertura di {count} connessioni…", "연결 {count}개 여는 중…", "Otwieranie połączeń: {count}…", "Abrindo {count} conexões…", "Открытие подключений: {count}…"],
    "Open all connections": ["Ouvrir toutes les connexions", "Alle Verbindungen öffnen", "Apri tutte le connessioni", "모든 연결 열기", "Otwórz wszystkie połączenia", "Abrir todas as conexões", "Открыть все подключения"],
    "Open all the connections of a group, e.g. prod/web (can be repeated)": ["Ouvrir toutes les connexions d'un groupe, p. ex. prod/web (répétable)", "Alle Verbindungen einer Gruppe öffnen, z. B. prod/web (mehrfach möglich)", "Apri tutte le connessioni di un gruppo, es. prod/web (ripetibile)", "그룹의 모든 연결 열기, 예: prod/web (반복 가능)", "Otwórz wszystkie połączenia grupy, np. prod/web (można powtarzać)", "Abrir todas as conexões de um grupo, ex.: prod/web (repetível)", "Открыть все подключения группы, например prod/web (можно повторять)"],
    "No group named “{name}”": ["Aucun groupe nommé « {name} »", "Keine Gruppe namens „{name}“", "Nessun gruppo chiamato «{name}»", "“{name}” 그룹이 없습니다", "Brak grupy o nazwie „{name}”", "Nenhum grupo chamado “{name}”", "Нет группы «{name}»"],
    "Group duplicated": ["Groupe dupliqué", "Gruppe dupliziert", "Gruppo duplicato", "그룹을 복제했습니다", "Grupę zduplikowano", "Grupo duplicado", "Группа продублирована"],
    "Connection duplicated": ["Connexion dupliquée", "Verbindung dupliziert", "Connessione duplicata", "연결을 복제했습니다", "Połączenie zduplikowano", "Conexão duplicada", "Подключение продублировано"],
    "Delete connection?": ["Supprimer la connexion ?", "Verbindung löschen?", "Eliminare la connessione?", "연결을 삭제할까요?", "Usunąć połączenie?", "Excluir a conexão?", "Удалить подключение?"],
    "“{name}” will be removed from the configuration.": ["« {name} » sera retirée de la configuration.", "„{name}“ wird aus der Konfiguration entfernt.", "«{name}» verrà rimossa dalla configurazione.", "“{name}”이(가) 설정에서 제거됩니다.", "„{name}” zostanie usunięte z konfiguracji.", "“{name}” será removida da configuração.", "«{name}» будет удалено из настроек."],
    "Delete": ["Supprimer", "Löschen", "Elimina", "삭제", "Usuń", "Excluir", "Удалить"],
    "(closed)": ["(fermée)", "(geschlossen)", "(chiusa)", "(닫힘)", "(zamknięta)", "(fechada)", "(закрыта)"],
    "This tab has no connection to reopen": ["Cet onglet n'a aucune connexion à rouvrir", "Dieser Tab hat keine Verbindung zum Wiederöffnen", "Questa scheda non ha connessioni da riaprire", "이 탭에는 다시 열 연결이 없습니다", "Ta karta nie ma połączenia do ponownego otwarcia", "Esta aba não tem conexão para reabrir", "У этой вкладки нет подключения для повторного открытия"],
    "The session is still running": ["La session est encore active", "Die Sitzung läuft noch", "La sessione è ancora attiva", "세션이 아직 실행 중입니다", "Sesja nadal działa", "A sessão ainda está em execução", "Сеанс всё ещё работает"],
    "{title} (failed: {error})": ["{title} (échec : {error})", "{title} (fehlgeschlagen: {error})", "{title} (errore: {error})", "{title} (실패: {error})", "{title} (błąd: {error})", "{title} (falhou: {error})", "{title} (ошибка: {error})"],
    "Preferences": ["Préférences", "Einstellungen", "Preferenze", "환경설정", "Preferencje", "Preferências", "Настройки"],
    "Terminal": ["Terminal", "Terminal", "Terminale", "터미널", "Terminal", "Terminal", "Терминал"],
    "Font": ["Police", "Schriftart", "Carattere", "글꼴", "Czcionka", "Fonte", "Шрифт"],
    "Scrollback lines": ["Lignes de défilement", "Zeilen im Verlauf", "Righe di scorrimento", "스크롤백 줄 수", "Liczba linii przewijania", "Linhas de rolagem", "Строки прокрутки"],
    "Terminal type (TERM)": ["Type de terminal (TERM)", "Terminaltyp (TERM)", "Tipo di terminale (TERM)", "터미널 유형 (TERM)", "Typ terminala (TERM)", "Tipo de terminal (TERM)", "Тип терминала (TERM)"],
    "Logs": ["Journaux", "Protokolle", "Log", "로그", "Dzienniki", "Logs", "Журналы"],
    "Log folder (empty for the default)": ["Dossier des journaux (vide pour le défaut)", "Protokollordner (leer für Standard)", "Cartella dei log (vuoto per il predefinito)", "로그 폴더 (비워 두면 기본값)", "Folder dzienników (puste = domyślny)", "Pasta de logs (vazio para o padrão)", "Папка журналов (пусто — по умолчанию)"],
    "Update available": ["Mise à jour disponible", "Aktualisierung verfügbar", "Aggiornamento disponibile", "업데이트 있음", "Dostępna aktualizacja", "Atualização disponível", "Доступно обновление"],
    "A new version is available at {url}": ["Une nouvelle version est disponible sur {url}", "Eine neue Version ist verfügbar unter {url}", "È disponibile una nuova versione su {url}", "새 버전을 {url}에서 사용할 수 있습니다", "Nowa wersja jest dostępna pod adresem {url}", "Uma nova versão está disponível em {url}", "Новая версия доступна по адресу {url}"],
    "Current version: {current}": ["Version actuelle : {current}", "Aktuelle Version: {current}", "Versione attuale: {current}", "현재 버전: {current}", "Obecna wersja: {current}", "Versão atual: {current}", "Текущая версия: {current}"],
    "New version: {new}": ["Nouvelle version : {new}", "Neue Version: {new}", "Nuova versione: {new}", "새 버전: {new}", "Nowa wersja: {new}", "Nova versão: {new}", "Новая версия: {new}"],
    "Close": ["Fermer", "Schließen", "Chiudi", "닫기", "Zamknij", "Fechar", "Закрыть"],
    "Updates": ["Mises à jour", "Aktualisierungen", "Aggiornamenti", "업데이트", "Aktualizacje", "Atualizações", "Обновления"],
    "Check for updates at startup": ["Rechercher les mises à jour au démarrage", "Beim Start nach Aktualisierungen suchen", "Cerca aggiornamenti all'avvio", "시작 시 업데이트 확인", "Sprawdzaj aktualizacje przy starcie", "Verificar atualizações ao iniciar", "Проверять обновления при запуске"],
    "{count} saved password(s) could not be decrypted and were kept unchanged.": ["{count} mot(s) de passe enregistré(s) n'ont pas pu être déchiffrés ; ils sont conservés tels quels.", "{count} gespeicherte(s) Passwort/Passwörter konnte(n) nicht entschlüsselt werden und blieb(en) unverändert.", "{count} password salvate non possono essere decifrate e sono state mantenute invariate.", "저장된 비밀번호 {count}개를 복호화할 수 없어 그대로 보존했습니다.", "{count} zapisanych haseł nie można odszyfrować; zostały zachowane bez zmian.", "{count} senha(s) salva(s) não puderam ser descriptografadas e foram mantidas sem alteração.", "Не удалось расшифровать сохранённые пароли ({count}); они оставлены без изменений."],
    "A group cannot be moved into itself": ["Un groupe ne peut pas être déplacé dans lui-même", "Eine Gruppe kann nicht in sich selbst verschoben werden", "Un gruppo non può essere spostato dentro se stesso", "그룹을 자기 자신 안으로 옮길 수 없습니다", "Grupy nie można przenieść do niej samej", "Um grupo não pode ser movido para dentro de si mesmo", "Нельзя переместить группу в саму себя"],
    "Background color": ["Couleur de fond", "Hintergrundfarbe", "Colore di sfondo", "배경색", "Kolor tła", "Cor de fundo", "Цвет фона"],
    "Colors": ["Couleurs", "Farben", "Colori", "색상", "Kolory", "Cores", "Цвета"],
    "Connection moved": ["Connexion déplacée", "Verbindung verschoben", "Connessione spostata", "연결을 옮겼습니다", "Połączenie przeniesiono", "Conexão movida", "Подключение перемещено"],
    "Custom colors": ["Couleurs personnalisées", "Eigene Farben", "Colori personalizzati", "사용자 지정 색상", "Własne kolory", "Cores personalizadas", "Свои цвета"],
    "Custom colors for this connection": ["Couleurs personnalisées pour cette connexion", "Eigene Farben für diese Verbindung", "Colori personalizzati per questa connessione", "이 연결에 사용자 지정 색상 사용", "Własne kolory dla tego połączenia", "Cores personalizadas para esta conexão", "Свои цвета для этого подключения"],
    "Group moved": ["Groupe déplacé", "Gruppe verschoben", "Gruppo spostato", "그룹을 옮겼습니다", "Grupę przeniesiono", "Grupo movido", "Группа перемещена"],
    "Merge panes": ["Fusionner les panneaux", "Bereiche zusammenführen", "Unisci i riquadri", "창 합치기", "Scal panele", "Mesclar painéis", "Объединить панели"],
    "Open at least two sessions to split the view": ["Ouvrez au moins deux sessions pour scinder la vue", "Öffnen Sie mindestens zwei Sitzungen, um die Ansicht zu teilen", "Apri almeno due sessioni per dividere la vista", "화면을 나누려면 세션을 두 개 이상 여세요", "Otwórz co najmniej dwie sesje, aby podzielić widok", "Abra pelo menos duas sessões para dividir a visualização", "Откройте не менее двух сеансов, чтобы разделить вид"],
    "Move to the right": ["Déplacer à droite", "Nach rechts verschieben", "Sposta a destra", "오른쪽으로 옮기기", "Przenieś w prawo", "Mover para a direita", "Переместить вправо"],
    "Move below": ["Déplacer en dessous", "Nach unten verschieben", "Sposta sotto", "아래로 옮기기", "Przenieś w dół", "Mover para baixo", "Переместить вниз"],
    "This tab is already closed": ["Cet onglet est déjà fermé", "Dieser Tab ist bereits geschlossen", "Questa scheda è già chiusa", "이 탭은 이미 닫혔습니다", "Ta karta jest już zamknięta", "Esta aba já foi fechada", "Эта вкладка уже закрыта"],
    "Rename": ["Renommer", "Umbenennen", "Rinomina", "이름 바꾸기", "Zmień nazwę", "Renomear", "Переименовать"],
    "Rename the tab": ["Renommer l'onglet", "Tab umbenennen", "Rinomina la scheda", "탭 이름 바꾸기", "Zmień nazwę karty", "Renomear a aba", "Переименовать вкладку"],
    "Split side by side": ["Scinder côte à côte", "Nebeneinander teilen", "Dividi affiancati", "좌우로 나누기", "Podziel obok siebie", "Dividir lado a lado", "Разделить рядом"],
    "Split the terminal area": ["Scinder la zone des terminaux", "Terminalbereich teilen", "Dividi l'area dei terminali", "터미널 영역 나누기", "Podziel obszar terminali", "Dividir a área dos terminais", "Разделить область терминалов"],
    "Split top and bottom": ["Scinder haut et bas", "Oben und unten teilen", "Dividi sopra e sotto", "상하로 나누기", "Podziel góra i dół", "Dividir em cima e embaixo", "Разделить сверху и снизу"],
    "Text color": ["Couleur du texte", "Textfarbe", "Colore del testo", "글자색", "Kolor tekstu", "Cor do texto", "Цвет текста"],
    "Used by connections that have no colors of their own. Apply to new tabs.": ["Utilisées par les connexions sans couleurs propres. S'appliquent aux nouveaux onglets.", "Gilt für Verbindungen ohne eigene Farben. Wirkt auf neue Tabs.", "Usati dalle connessioni senza colori propri. Valgono per le nuove schede.", "자체 색상이 없는 연결에 사용됩니다. 새 탭에 적용됩니다.", "Używane przez połączenia bez własnych kolorów. Dotyczy nowych kart.", "Usadas pelas conexões sem cores próprias. Valem para as novas abas.", "Используются подключениями без собственных цветов. Применяются к новым вкладкам."],
    "Configuration reloaded": ["Configuration rechargée", "Konfiguration neu geladen", "Configurazione ricaricata", "설정을 다시 불러왔습니다", "Konfiguracja przeładowana", "Configuração recarregada", "Конфигурация перезагружена"],
    "Could not reload the configuration: {error}": ["Rechargement de la configuration impossible : {error}", "Konfiguration konnte nicht neu geladen werden: {error}", "Impossibile ricaricare la configurazione: {error}", "설정을 다시 불러올 수 없습니다: {error}", "Nie można przeładować konfiguracji: {error}", "Não foi possível recarregar a configuração: {error}", "Не удалось перезагрузить конфигурацию: {error}"],
    "Could not load the local configuration: {error}": ["Impossible de charger la configuration locale : {error}", "Die lokale Konfiguration konnte nicht geladen werden: {error}", "Impossibile caricare la configurazione locale: {error}", "로컬 구성을 불러올 수 없습니다: {error}", "Nie można wczytać konfiguracji lokalnej: {error}", "Não foi possível carregar a configuração local: {error}", "Не удалось загрузить локальную конфигурацию: {error}"],
    "Could not open {name}: {error}": ["Impossible d'ouvrir {name} : {error}", "{name} konnte nicht geöffnet werden: {error}", "Impossibile aprire {name}: {error}", "{name}을(를) 열 수 없습니다: {error}", "Nie można otworzyć {name}: {error}", "Não foi possível abrir {name}: {error}", "Не удалось открыть {name}: {error}"],
    "No open session": ["Aucune session ouverte", "Keine offene Sitzung", "Nessuna sessione aperta", "열린 세션이 없습니다", "Brak otwartej sesji", "Nenhuma sessão aberta", "Нет открытых сеансов"],
    "Connections": ["Connexions", "Verbindungen", "Connessioni", "연결", "Połączenia", "Conexões", "Подключения"],
    "Select a connection and press Enter": ["Sélectionnez une connexion et appuyez sur Entrée", "Verbindung auswählen und Enter drücken", "Seleziona una connessione e premi Invio", "연결을 선택하고 Enter를 누르세요", "Wybierz połączenie i naciśnij Enter", "Selecione uma conexão e pressione Enter", "Выберите подключение и нажмите Enter"],
    "Actions": ["Actions", "Aktionen", "Azioni", "동작", "Akcje", "Ações", "Действия"],
    "Reconnect": ["Reconnecter", "Neu verbinden", "Riconnetti", "다시 연결", "Połącz ponownie", "Reconectar", "Переподключить"],
    "Split": ["Scinder", "Teilen", "Dividi", "나누기", "Podziel", "Dividir", "Разделить"],
    "Arrows move · Enter open · h/l fold": ["Flèches : naviguer · Entrée : ouvrir · h/l : plier", "Pfeile: bewegen · Enter: öffnen · h/l: falten", "Frecce: sposta · Invio: apri · h/l: piega", "화살표: 이동 · Enter: 열기 · h/l: 접기", "Strzałki: ruch · Enter: otwórz · h/l: złóż", "Setas: mover · Enter: abrir · h/l: recolher", "Стрелки: выбор · Enter: открыть · h/l: свернуть"],
    "{key} terminal": ["{key} : terminal", "{key}: Terminal", "{key}: terminale", "{key}: 터미널", "{key}: terminal", "{key}: terminal", "{key}: терминал"],
    "{key} quit": ["{key} : quitter", "{key}: beenden", "{key}: esci", "{key}: 종료", "{key}: wyjście", "{key}: sair", "{key}: выход"],
    "{key} top/bottom": ["{key} : haut/bas", "{key}: oben/unten", "{key}: sopra/sotto", "{key}: 상/하", "{key}: góra/dół", "{key}: cima/baixo", "{key}: сверху/снизу"],
    "{key} side by side": ["{key} : côte à côte", "{key}: nebeneinander", "{key}: affiancati", "{key}: 좌우", "{key}: obok siebie", "{key}: lado a lado", "{key}: рядом"],
    "{key} merge": ["{key} : fusionner", "{key}: zusammenführen", "{key}: unisci", "{key}: 합치기", "{key}: połącz", "{key}: juntar", "{key}: объединить"],
    "{key} pane": ["{key} : volet", "{key}: Bereich", "{key}: riquadro", "{key}: 분할 창", "{key}: panel", "{key}: painel", "{key}: панель"],
    "{key} sidebar": ["{key} : barre latérale", "{key}: Seitenleiste", "{key}: barra laterale", "{key}: 사이드바", "{key}: panel boczny", "{key}: barra lateral", "{key}: боковая панель"],
    "{key} local": ["{key} : terminal local", "{key}: lokales Terminal", "{key}: terminale locale", "{key}: 로컬 터미널", "{key}: terminal lokalny", "{key}: terminal local", "{key}: локальный терминал"],
    "{key} split": ["{key} : scinder", "{key}: teilen", "{key}: dividi", "{key}: 화면 나누기", "{key}: podziel", "{key}: dividir", "{key}: разделить"],
    "{key} next": ["{key} : onglet suivant", "{key}: nächster Tab", "{key}: scheda successiva", "{key}: 다음 탭", "{key}: następna karta", "{key}: próxima aba", "{key}: следующая вкладка"],
    "{key} close": ["{key} : fermer", "{key}: schließen", "{key}: chiudi", "{key}: 닫기", "{key}: zamknij", "{key}: fechar", "{key}: закрыть"],
}

HEADERS = {
    "fr": ("Français", "fr"),
    "de": ("Deutsch", "de"),
    "it": ("Italiano", "it"),
    "ko": ("한국어", "ko"),
    "pl": ("Polski", "pl"),
    "pt_BR": ("Português (Brasil)", "pt_BR"),
    "ru": ("Русский", "ru"),
}

PLACEHOLDER = re.compile(r"\{[a-z]+\}")


def unescape(s):
    return s.replace('\\"', '"').replace("\\\\", "\\")


def escape(s):
    return s.replace("\\", "\\\\").replace('"', '\\"')


def header(lang):
    return (
        f"# {HEADERS[lang][0]} translation of GCM.\n"
        'msgid ""\n'
        'msgstr ""\n'
        '"Project-Id-Version: gcm\\n"\n'
        f'"Language: {lang}\\n"\n'
        '"Last-Translator: GCM contributors\\n"\n'
        f'"Language-Team: {HEADERS[lang][0]}\\n"\n'
        '"PO-Revision-Date: 2026-11-13 00:00+0100\\n"\n'
        '"MIME-Version: 1.0\\n"\n'
        '"Content-Type: text/plain; charset=UTF-8\\n"\n'
        '"Content-Transfer-Encoding: 8bit\\n"\n\n'
    )


def main():
    for msgid, row in TRANSLATIONS.items():
        assert len(row) == len(LANGS), f"wrong number of translations for {msgid!r}"
        for lang, text in zip(LANGS, row):
            assert sorted(PLACEHOLDER.findall(msgid)) == sorted(PLACEHOLDER.findall(text)), (
                f"placeholders differ for {lang}: {msgid!r}"
            )

    pot = (ROOT / "po" / "gcm.pot").read_text(encoding="utf-8")
    msgids = [unescape(m.group(1)) for m in re.finditer(r'^msgid "((?:[^"\\]|\\.)*)"$', pot, re.M)]
    msgids = [m for m in msgids if m]
    missing = [m for m in msgids if m not in TRANSLATIONS]
    unknown = [m for m in TRANSLATIONS if m not in msgids]
    if missing or unknown:
        raise SystemExit(f"table and template differ; missing={missing} unknown={unknown}")

    for index, lang in enumerate(LANGS):
        entries = []
        for msgid in msgids:
            text = TRANSLATIONS[msgid][index]
            entries.append(f'msgid "{escape(msgid)}"\nmsgstr "{escape(text)}"\n')
        (ROOT / "po" / f"{lang}.po").write_text(header(lang) + "\n".join(entries), encoding="utf-8")
        print(f"po/{lang}.po: {len(entries)} entries")


if __name__ == "__main__":
    main()
