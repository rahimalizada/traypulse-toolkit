use super::*;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

pub const LANGUAGES: &[&str] = &[
  "Windows",
  "English",
  "Deutsch",
  "Español",
  "Français",
  "Português (Brasil)",
  "Türkçe",
  "Русский",
  "Українська",
  "简体中文",
  "繁體中文",
  "日本語",
  "한국어",
  "العربية",
  "עברית",
];

// Navigation, section names and setting names use the same stable indices in each language.
const TEXT:[&str;14]=[
"Processes|Performance|Services|Startup|Connections|History|Components|Settings|About|Language and appearance|Startup and tray|Keyboard shortcuts|Permissions|Animations|Data and history|AI access|Rules|Updates|Import and export|Search settings|Display language|Theme|Navigation position|Interface scale|Font size|Interface font|Monospaced font|Process overview band|Hide system processes|Accent color|Region|Units|Window backdrop|Startup page|Reopen from tray|Motion|Charts|Refresh interval|Connections interval|Hide details|Process view|Time format|Show title search|Tray interval|Request elevation|Close to tray|Global shortcut|Start with Windows|Keyboard help|Import|Export|Reset|Light|Dark|Side|Top|Off|On|Automatic",
"Prozesse|Leistung|Dienste|Autostart|Verbindungen|Verlauf|Komponenten|Einstellungen|Info|Sprache und Darstellung|Start und Infobereich|Tastenkürzel|Berechtigungen|Animationen|Daten und Verlauf|KI-Zugriff|Regeln|Updates|Import und Export|Einstellungen suchen|Anzeigesprache|Design|Navigation|Skalierung|Schriftgröße|Schriftart|Festbreitenschrift|Prozessübersicht|Systemprozesse ausblenden|Akzentfarbe|Region|Einheiten|Fensterhintergrund|Startseite|Erneut öffnen|Bewegung|Diagramme|Aktualisierung|Verbindungen|Details ausblenden|Prozessansicht|Zeitformat|Titelsuche|Symbolintervall|Administratorrechte anfragen|In Infobereich schließen|Globales Kürzel|Mit Windows starten|Tastaturhilfe|Importieren|Exportieren|Zurücksetzen|Hell|Dunkel|Seite|Oben|Aus|Ein|Automatisch",
"Procesos|Rendimiento|Servicios|Inicio|Conexiones|Historial|Componentes|Configuración|Acerca de|Idioma y apariencia|Inicio y bandeja|Atajos de teclado|Permisos|Animaciones|Datos e historial|Acceso de IA|Reglas|Actualizaciones|Importar y exportar|Buscar ajustes|Idioma|Tema|Navegación|Escala|Tamaño de fuente|Fuente de interfaz|Fuente monoespaciada|Resumen de procesos|Ocultar procesos del sistema|Color de énfasis|Región|Unidades|Fondo de ventana|Página inicial|Reabrir|Movimiento|Gráficos|Actualización|Intervalo de conexiones|Ocultar detalles|Vista de procesos|Formato de hora|Mostrar búsqueda|Intervalo de bandeja|Solicitar elevación|Cerrar a la bandeja|Atajo global|Iniciar con Windows|Ayuda de teclado|Importar|Exportar|Restablecer|Claro|Oscuro|Lateral|Arriba|No|Sí|Automático",
"Processus|Performances|Services|Démarrage|Connexions|Historique|Composants|Paramètres|À propos|Langue et apparence|Démarrage et zone de notification|Raccourcis clavier|Autorisations|Animations|Données et historique|Accès IA|Règles|Mises à jour|Importer et exporter|Rechercher un paramètre|Langue d’affichage|Thème|Navigation|Échelle|Taille du texte|Police d’interface|Police à chasse fixe|Aperçu des processus|Masquer les processus système|Couleur d’accentuation|Région|Unités|Arrière-plan|Page de démarrage|Rouvrir|Mouvement|Graphiques|Actualisation|Intervalle des connexions|Masquer les détails|Vue des processus|Format horaire|Afficher la recherche|Intervalle des icônes|Demander une élévation|Réduire à la fermeture|Raccourci global|Démarrer avec Windows|Aide clavier|Importer|Exporter|Réinitialiser|Clair|Sombre|Côté|Haut|Non|Oui|Automatique",
"Processos|Desempenho|Serviços|Inicialização|Conexões|Histórico|Componentes|Configurações|Sobre|Idioma e aparência|Inicialização e bandeja|Atalhos de teclado|Permissões|Animações|Dados e histórico|Acesso de IA|Regras|Atualizações|Importar e exportar|Pesquisar configurações|Idioma de exibição|Tema|Navegação|Escala|Tamanho da fonte|Fonte da interface|Fonte monoespaçada|Visão de processos|Ocultar processos do sistema|Cor de destaque|Região|Unidades|Fundo da janela|Página inicial|Reabrir|Movimento|Gráficos|Atualização|Intervalo de conexões|Ocultar detalhes|Visão de processos|Formato de hora|Mostrar pesquisa|Intervalo da bandeja|Solicitar elevação|Fechar na bandeja|Atalho global|Iniciar com Windows|Ajuda do teclado|Importar|Exportar|Redefinir|Claro|Escuro|Lado|Topo|Não|Sim|Automático",
"İşlemler|Performans|Hizmetler|Başlangıç|Bağlantılar|Geçmiş|Bileşenler|Ayarlar|Hakkında|Dil ve görünüm|Başlangıç ve tepsi|Klavye kısayolları|İzinler|Animasyonlar|Veri ve geçmiş|YZ erişimi|Kurallar|Güncellemeler|İçe ve dışa aktar|Ayarlarda ara|Görüntü dili|Tema|Gezinme|Ölçek|Yazı boyutu|Arayüz yazı tipi|Eş aralıklı yazı tipi|İşlem özeti|Sistem işlemlerini gizle|Vurgu rengi|Bölge|Birimler|Pencere arka planı|Başlangıç sayfası|Yeniden aç|Hareket|Grafikler|Yenileme|Bağlantı aralığı|Ayrıntıları gizle|İşlem görünümü|Saat biçimi|Arama kutusu|Tepsi aralığı|Yönetici izni iste|Tepsiye kapat|Genel kısayol|Windows ile başlat|Klavye yardımı|İçe aktar|Dışa aktar|Sıfırla|Açık|Koyu|Yan|Üst|Kapalı|Açık|Otomatik",
"Процессы|Производительность|Службы|Автозагрузка|Подключения|Журнал|Компоненты|Параметры|О программе|Язык и оформление|Запуск и трей|Горячие клавиши|Разрешения|Анимации|Данные и журнал|Доступ ИИ|Правила|Обновления|Импорт и экспорт|Поиск параметров|Язык интерфейса|Тема|Навигация|Масштаб|Размер шрифта|Шрифт интерфейса|Моноширинный шрифт|Обзор процессов|Скрывать системные процессы|Цвет акцента|Регион|Единицы|Фон окна|Начальная страница|Повторное открытие|Движение|Графики|Обновление|Интервал подключений|Скрыть сведения|Вид процессов|Формат времени|Строка поиска|Интервал трея|Запрос прав|Свернуть в трей|Глобальное сочетание|Запускать с Windows|Справка|Импорт|Экспорт|Сброс|Светлая|Тёмная|Сбоку|Сверху|Выкл.|Вкл.|Авто",
"Процеси|Продуктивність|Служби|Автозапуск|З’єднання|Історія|Компоненти|Налаштування|Про програму|Мова й вигляд|Запуск і трей|Сполучення клавіш|Дозволи|Анімації|Дані й історія|Доступ ШІ|Правила|Оновлення|Імпорт та експорт|Пошук налаштувань|Мова інтерфейсу|Тема|Навігація|Масштаб|Розмір шрифту|Шрифт інтерфейсу|Моноширинний шрифт|Огляд процесів|Приховати системні процеси|Колір акценту|Регіон|Одиниці|Тло вікна|Початкова сторінка|Відкрити знову|Рух|Графіки|Оновлення|Інтервал з’єднань|Приховати деталі|Вигляд процесів|Формат часу|Рядок пошуку|Інтервал трея|Запит прав|Згортати у трей|Глобальні клавіші|Запускати з Windows|Довідка|Імпорт|Експорт|Скинути|Світла|Темна|Збоку|Зверху|Вимк.|Увімк.|Авто",
"进程|性能|服务|启动|连接|历史|组件|设置|关于|语言和外观|启动和托盘|键盘快捷键|权限|动画|数据和历史|AI 访问|规则|更新|导入和导出|搜索设置|显示语言|主题|导航位置|界面缩放|字号|界面字体|等宽字体|进程概览|隐藏系统进程|强调色|区域|单位|窗口背景|启动页|从托盘重新打开|动态效果|图表|刷新间隔|连接刷新间隔|隐藏详情|进程视图|时间格式|标题栏搜索|托盘刷新间隔|请求提升权限|关闭到托盘|全局快捷键|随 Windows 启动|键盘帮助|导入|导出|重置|浅色|深色|侧边|顶部|关|开|自动",
"處理程序|效能|服務|啟動|連線|歷程|元件|設定|關於|語言與外觀|啟動與系統匣|鍵盤快速鍵|權限|動畫|資料與歷程|AI 存取|規則|更新|匯入與匯出|搜尋設定|顯示語言|佈景主題|導覽位置|介面縮放|字型大小|介面字型|等寬字型|處理程序概覽|隱藏系統處理程序|強調色|地區|單位|視窗背景|啟動頁|從系統匣重新開啟|動態效果|圖表|重新整理間隔|連線間隔|隱藏詳細資料|處理程序檢視|時間格式|標題列搜尋|系統匣間隔|要求提高權限|關閉至系統匣|全域快速鍵|隨 Windows 啟動|鍵盤說明|匯入|匯出|重設|淺色|深色|側邊|頂端|關|開|自動",
"プロセス|パフォーマンス|サービス|スタートアップ|接続|履歴|コンポーネント|設定|概要|言語と外観|起動とトレイ|キーボード ショートカット|アクセス許可|アニメーション|データと履歴|AI アクセス|ルール|更新|インポートとエクスポート|設定を検索|表示言語|テーマ|ナビゲーション|表示倍率|フォント サイズ|画面のフォント|等幅フォント|プロセス概要|システム プロセスを隠す|アクセント カラー|地域|単位|ウィンドウの背景|起動ページ|トレイから再表示|動き|グラフ|更新間隔|接続の更新間隔|詳細を隠す|プロセス表示|時刻形式|検索欄|トレイの更新間隔|昇格を要求|トレイに閉じる|グローバル キー|Windows と共に起動|キー操作|インポート|エクスポート|リセット|ライト|ダーク|横|上|オフ|オン|自動",
"프로세스|성능|서비스|시작 앱|연결|기록|구성 요소|설정|정보|언어 및 모양|시작 및 트레이|키보드 단축키|권한|애니메이션|데이터 및 기록|AI 액세스|규칙|업데이트|가져오기 및 내보내기|설정 검색|표시 언어|테마|탐색 위치|인터페이스 배율|글꼴 크기|화면 글꼴|고정폭 글꼴|프로세스 개요|시스템 프로세스 숨기기|강조색|지역|단위|창 배경|시작 페이지|트레이에서 다시 열기|동작|차트|새로 고침 간격|연결 간격|세부 정보 숨기기|프로세스 보기|시간 형식|검색 표시|트레이 간격|권한 상승 요청|트레이로 닫기|전역 단축키|Windows 시작 시 실행|키보드 도움말|가져오기|내보내기|초기화|밝게|어둡게|측면|위|끄기|켜기|자동",
"العمليات|الأداء|الخدمات|بدء التشغيل|الاتصالات|السجل|المكونات|الإعدادات|حول|اللغة والمظهر|بدء التشغيل والدرج|اختصارات لوحة المفاتيح|الأذونات|الحركات|البيانات والسجل|وصول الذكاء الاصطناعي|القواعد|التحديثات|الاستيراد والتصدير|البحث في الإعدادات|لغة العرض|السمة|موضع التنقل|مقياس الواجهة|حجم الخط|خط الواجهة|خط ثابت العرض|ملخص العمليات|إخفاء عمليات النظام|لون التمييز|المنطقة|الوحدات|خلفية النافذة|صفحة البدء|إعادة الفتح|الحركة|المخططات|فترة التحديث|فترة الاتصالات|إخفاء التفاصيل|عرض العمليات|تنسيق الوقت|إظهار البحث|فترة الدرج|طلب صلاحيات المسؤول|إغلاق إلى الدرج|اختصار عام|البدء مع Windows|مساعدة لوحة المفاتيح|استيراد|تصدير|إعادة ضبط|فاتح|داكن|جانب|أعلى|إيقاف|تشغيل|تلقائي",
"תהליכים|ביצועים|שירותים|הפעלה|חיבורים|היסטוריה|רכיבים|הגדרות|אודות|שפה ומראה|הפעלה ומגש|קיצורי מקשים|הרשאות|הנפשות|נתונים והיסטוריה|גישת בינה מלאכותית|כללים|עדכונים|ייבוא וייצוא|חיפוש בהגדרות|שפת תצוגה|ערכת נושא|מיקום ניווט|קנה מידה|גודל גופן|גופן ממשק|גופן ברוחב קבוע|סקירת תהליכים|הסתרת תהליכי מערכת|צבע הדגשה|אזור|יחידות|רקע חלון|דף פתיחה|פתיחה מחדש|תנועה|תרשימים|מרווח רענון|מרווח חיבורים|הסתרת פרטים|תצוגת תהליכים|תבנית שעה|הצגת חיפוש|מרווח מגש|בקשת הרשאות|סגירה למגש|קיצור כללי|הפעלה עם Windows|עזרת מקלדת|ייבוא|ייצוא|איפוס|בהיר|כהה|צד|למעלה|כבוי|פעיל|אוטומטי"
];
pub fn system(id: u16) -> usize {
  match id & 1023 {
    7 => 2,
    10 => 3,
    12 => 4,
    22 => 5,
    31 => 6,
    25 => 7,
    34 => 8,
    4 => {
      if matches!(id, 0x404 | 0xc04 | 0x1404) {
        10
      } else {
        9
      }
    }
    17 => 11,
    18 => 12,
    1 => 13,
    13 => 14,
    _ => 1,
  }
}
thread_local! {static SYSTEM_LANG:usize=unsafe{system(GetUserDefaultUILanguage())};}
pub fn lang() -> usize {
  match pref(LANGUAGE) {
    0 => SYSTEM_LANG.with(|&v| v),
    n => n,
  }
}
pub fn tr(i: usize) -> &'static str {
  TEXT[lang() - 1].split('|').nth(i).unwrap_or("")
}
pub fn rtl() -> bool {
  lang() >= 13
}
#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn complete_catalog() {
    for (i, line) in TEXT.iter().enumerate() {
      assert_eq!(line.split('|').count(), 59, "{}", LANGUAGES[i + 1]);
      assert!(!line.contains("||"))
    }
    assert_eq!(system(0x404), 10);
    assert_eq!(system(0x804), 9);
    assert_eq!(system(0x40d), 14);
  }
}
