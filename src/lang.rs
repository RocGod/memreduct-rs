// UI translations. English text is the key; each row is [English, 简体中文, 繁體中文, Français].
// Placeholders are {0}, {1}, ...: fill them with `f`. A missing key falls back to the English text.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

// 0 English, 1 简体中文, 2 繁體中文, 3 Français (column in TABLE minus 0).
static LANG: AtomicUsize = AtomicUsize::new(0);

// Setting values: 0 = follow Windows, 1..=4 = English, 简体中文, 繁體中文, Français.
pub const NAMES: [&str; 5] = ["Auto", "English", "简体中文", "繁體中文", "Français"];

pub fn set(setting: u32) {
    let l = match setting {
        0 => {
            let id = unsafe { GetUserDefaultUILanguage() };
            match id & 0x3ff {
                0x04 if matches!(id, 0x0404 | 0x0c04 | 0x1404 | 0x7c04) => 2, // zh-TW, zh-HK, zh-MO, zh-Hant
                0x04 => 1,
                0x0c => 3,
                _ => 0,
            }
        }
        n => (n as usize - 1).min(3),
    };
    LANG.store(l, Relaxed);
}

pub fn tr(en: &'static str) -> &'static str {
    match LANG.load(Relaxed) {
        0 => en,
        l => TABLE.iter().find(|r| r[0] == en).map_or(en, |r| r[l]),
    }
}

pub fn f(t: &str, args: &[&str]) -> String {
    let mut out = t.to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

pub const TABLE: &[[&str; 4]] = &[
    ["Required administrator privileges. Please run the program as administrator.", "需要管理员权限，请以管理员身份运行本程序。", "需要系統管理員權限，請以系統管理員身分執行本程式。", "Privilèges d'administrateur requis. Veuillez exécuter le programme en tant qu'administrateur."],
    ["Physical memory", "物理内存", "實體記憶體", "Mémoire physique"],
    ["Page file", "页面文件", "分頁檔", "Fichier d'échange"],
    ["System cache", "系统缓存", "系統快取", "Cache système"],
    ["Working set", "工作集", "工作集", "Jeu de travail"],
    ["System file cache", "系统文件缓存", "系統檔案快取", "Cache de fichiers système"],
    ["Standby list (priority 0)", "备用列表（优先级 0）", "待命清單（優先順序 0）", "Liste de secours (priorité 0)"],
    ["Standby list", "备用列表", "待命清單", "Liste de secours"],
    ["Modified page list", "已修改页面列表", "已修改頁面清單", "Liste des pages modifiées"],
    ["Combine memory lists", "合并内存列表", "合併記憶體清單", "Fusionner les listes de mémoire"],
    ["Registry cache", "注册表缓存", "登錄檔快取", "Cache du Registre"],
    ["Modified file cache", "已修改文件缓存", "已修改檔案快取", "Cache de fichiers modifiés"],
    ["No releases published yet", "尚未发布任何版本", "尚未發佈任何版本", "Aucune version publiée pour le moment"],
    ["Update check failed (no connection?)", "检查更新失败（无网络连接？）", "檢查更新失敗（沒有網路連線？）", "Échec de la recherche de mises à jour (pas de connexion ?)"],
    ["Unexpected reply from GitHub", "GitHub 返回了意外的响应", "GitHub 傳回了非預期的回應", "Réponse inattendue de GitHub"],
    ["Up to date (v{0})", "已是最新版本（v{0}）", "已是最新版本（v{0}）", "À jour (v{0})"],
    ["{0} has no memreduct-rs.exe attached", "{0} 未附带 memreduct-rs.exe", "{0} 未附帶 memreduct-rs.exe", "{0} n'a pas de memreduct-rs.exe joint"],
    ["Download failed", "下载失败", "下載失敗", "Échec du téléchargement"],
    ["Downloaded file is not a valid program", "下载的文件不是有效的程序", "下載的檔案不是有效的程式", "Le fichier téléchargé n'est pas un programme valide"],
    ["Cannot locate the running program", "找不到正在运行的程序", "找不到正在執行的程式", "Impossible de localiser le programme en cours"],
    ["Updated to {0}", "已更新到 {0}", "已更新至 {0}", "Mis à jour vers {0}"],
    ["Could not replace the program file", "无法替换程序文件", "無法取代程式檔案", "Impossible de remplacer le fichier du programme"],
    ["Checking for updates…", "正在检查更新…", "正在檢查更新…", "Recherche de mises à jour…"],
    ["Update {0} is available (skipped)", "有可用更新 {0}（已跳过）", "有可用更新 {0}（已略過）", "La mise à jour {0} est disponible (ignorée)"],
    ["Version {0} is available (you have v{1}).\n\nUpdate now? The program will restart.", "有新版本 {0} 可用（当前为 v{1}）。\n\n是否立即更新？程序将重新启动。", "有新版本 {0} 可用（目前為 v{1}）。\n\n是否立即更新？程式將重新啟動。", "La version {0} est disponible (vous avez la v{1}).\n\nMettre à jour maintenant ? Le programme va redémarrer."],
    ["Downloading the update…", "正在下载更新…", "正在下載更新…", "Téléchargement de la mise à jour…"],
    ["Update {0} is available; not installed", "有可用更新 {0}；未安装", "有可用更新 {0}；未安裝", "La mise à jour {0} est disponible ; non installée"],
    ["Physical memory: {0}%\nPage file: {1}%\nSystem cache: {2}%", "物理内存：{0}%\n页面文件：{1}%\n系统缓存：{2}%", "實體記憶體：{0}%\n分頁檔：{1}%\n系統快取：{2}%", "Mémoire physique : {0} %\nFichier d'échange : {1} %\nCache système : {2} %"],
    ["Memory was released: {0} freed", "内存已释放：{0}", "記憶體已釋放：{0}", "Mémoire libérée : {0}"],
    ["{0} freed; not supported here: {1}", "已释放 {0}；此系统不支持：{1}", "已釋放 {0}；此系統不支援：{1}", "{0} libérés ; non pris en charge ici : {1}"],
    ["Select at least one region first", "请至少选择一个区域", "請至少選擇一個區域", "Sélectionnez d'abord au moins une région"],
    ["Clean these memory regions?\n\n{0}", "清理以下内存区域？\n\n{0}", "清理以下記憶體區域？\n\n{0}", "Nettoyer ces régions de mémoire ?\n\n{0}"],
    ["Dashboard", "仪表盘", "儀表板", "Accueil"],
    ["Regions", "区域", "區域", "Régions"],
    ["Auto clean", "自动清理", "自動清理", "Nettoyage auto"],
    ["Tray icon", "托盘图标", "系統匣圖示", "Icône zone notif."],
    ["General", "常规", "一般", "Général"],
    ["About", "关于", "關於", "À propos"],
    ["Clean when memory use reaches", "内存使用率达到以下值时清理", "記憶體使用率達到以下值時清理", "Nettoyer à partir de"],
    ["Clean on a timer", "定时清理", "定時清理", "Nettoyer selon un minuteur"],
    ["Also clean standby/modified lists", "同时清理备用/已修改列表", "同時清理待命/已修改清單", "Inclure listes secours/modifiées"],
    ["Show result notification", "显示清理结果通知", "顯示清理結果通知", "Notifier le résultat"],
    ["Notification sound", "通知声音", "通知音效", "Son de notification"],
    ["Log results to clean.log", "将结果记录到 clean.log", "將結果記錄到 clean.log", "Journal dans clean.log"],
    ["Ask before cleaning", "清理前询问", "清理前先詢問", "Demander avant de nettoyer"],
    ["Always on top", "窗口置顶", "視窗置頂", "Toujours au premier plan"],
    ["Start in the tray", "启动时最小化到托盘", "啟動時縮小到系統匣", "Démarrer réduit"],
    ["Global hotkey", "全局快捷键", "全域快速鍵", "Raccourci global"],
    ["Middle mouse button cleans", "鼠标中键清理", "滑鼠中鍵清理", "Le clic milieu nettoie"],
    ["Colour the icon by memory level", "图标颜色随内存等级变化", "圖示顏色隨記憶體等級變化", "Icône colorée selon le niveau"],
    ["Start with Windows", "开机自动启动", "開機時自動啟動", "Démarrer avec Windows"],
    ["Check for updates automatically", "自动检查更新", "自動檢查更新", "Mises à jour automatiques"],
    ["Timer interval", "定时间隔", "定時間隔", "Intervalle du minuteur"],
    ["Threshold", "阈值", "門檻", "Seuil"],
    ["Warning level", "警告级别", "警告等級", "Niveau d'avertissement"],
    ["Danger level", "危险级别", "危險等級", "Niveau critique"],
    ["Hotkey", "快捷键", "快速鍵", "Raccourci"],
    ["Language", "语言", "語言", "Langue"],
    ["Auto", "自动", "自動", "Auto"],
    ["{0} min", "{0} 分钟", "{0} 分鐘", "{0} min"],
    ["{0} h", "{0} 小时", "{0} 小時", "{0} h"],
    ["Used {0} GB   ·   Free {1} GB   ·   Total {2} GB", "已用 {0} GB   ·   可用 {1} GB   ·   共 {2} GB", "已用 {0} GB   ·   可用 {1} GB   ·   共 {2} GB", "Utilisé {0} Go   ·   Libre {1} Go   ·   Total {2} Go"],
    ["Clean memory", "清理内存", "清理記憶體", "Nettoyer la mémoire"],
    ["* May freeze the system briefly; auto clean skips these.", "* 可能使系统短暂卡顿；自动清理会跳过这些项。", "* 可能使系統短暫停頓；自動清理會略過這些項目。", "* Peut figer brièvement le système ; le nettoyage auto les ignore."],
    ["Threshold clean waits 30 seconds between runs.", "阈值清理两次之间至少间隔 30 秒。", "門檻清理兩次之間至少間隔 30 秒。", "Le nettoyage par seuil attend 30 secondes entre deux exécutions."],
    ["The timer counts from the last clean of any kind.", "定时从上一次清理（任何方式）起计算。", "定時從上一次清理（任何方式）起計算。", "Le minuteur compte depuis le dernier nettoyage, quel qu'il soit."],
    ["Normal", "正常", "正常", "Normal"],
    ["Warning", "警告", "警告", "Alerte"],
    ["Danger", "危险", "危險", "Critique"],
    ["Shows physical memory in use. Hover for page file and cache.", "显示已用物理内存；悬停可查看页面文件和缓存。", "顯示已用實體記憶體；游標停留可查看分頁檔和快取。", "Affiche la mémoire physique utilisée. Survolez pour le fichier d'échange et le cache."],
    ["A Rust rebuild of Mem Reduct by Henry++.", "由 Rust 重写的 Mem Reduct（作者 Henry++）。", "以 Rust 重新打造的 Mem Reduct（作者 Henry++）。", "Une réécriture en Rust de Mem Reduct par Henry++."],
    ["Command line", "命令行", "命令列", "Ligne de commande"],
    ["-clean        clean the saved regions", "-clean        清理已保存的区域", "-clean        清理已儲存的區域", "-clean        nettoie les régions enregistrées"],
    ["-clean:full   clean every region", "-clean:full   清理所有区域", "-clean:full   清理所有區域", "-clean:full   nettoie toutes les régions"],
    ["-minimized    start in the tray", "-minimized    启动时最小化到托盘", "-minimized    啟動時縮小到系統匣", "-minimized    démarre dans la zone de notification"],
    ["-help         show this list", "-help         显示此列表", "-help         顯示此清單", "-help         affiche cette liste"],
    ["Check for updates", "检查更新", "檢查更新", "Vérifier les mises à jour"],
    ["Cleaning the standby and modified lists can freeze the computer for about a minute. Keep it on?", "清理备用和已修改列表可能会使电脑卡顿约一分钟。仍要开启吗？", "清理待命和已修改清單可能使電腦停頓約一分鐘。仍要開啟嗎？", "Le nettoyage des listes de secours et modifiées peut figer l'ordinateur pendant environ une minute. Le garder activé ?"],
    ["Show", "显示", "顯示", "Afficher"],
    ["Exit", "退出", "結束", "Quitter"],
    ["Memory Cleaner\n\n-clean\tclean the saved regions\n-clean:full\tclean every region\n-minimized\tstart in the tray\n-help\tshow this list", "Memory Cleaner\n\n-clean\t清理已保存的区域\n-clean:full\t清理所有区域\n-minimized\t启动时最小化到托盘\n-help\t显示此列表", "Memory Cleaner\n\n-clean\t清理已儲存的區域\n-clean:full\t清理所有區域\n-minimized\t啟動時縮小到系統匣\n-help\t顯示此清單", "Memory Cleaner\n\n-clean\tnettoie les régions enregistrées\n-clean:full\tnettoie toutes les régions\n-minimized\tdémarre dans la zone de notification\n-help\taffiche cette liste"],
];

#[cfg(test)]
mod tests {
    use super::*;

    fn holes(s: &str) -> Vec<String> {
        let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split('}').next()).map(String::from).collect();
        v.sort();
        v
    }

    #[test]
    fn table_is_complete_and_placeholders_match() {
        for r in TABLE {
            for t in &r[1..] {
                assert!(!t.is_empty(), "empty translation for {:?}", r[0]);
                assert_eq!(holes(r[0]), holes(t), "placeholders differ in {t:?}");
            }
        }
        let keys: Vec<_> = TABLE.iter().map(|r| r[0]).collect();
        assert!(keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k)), "duplicate key");
    }

    // Every literal passed to tr("...") in the program must have a row, or that text would stay English.
    #[test]
    fn every_used_key_exists() {
        let src = include_str!("main.rs");
        let mut n = 0;
        for part in src.split("tr(\"").skip(1) {
            let key = part.split("\")").next().unwrap().replace("\\n", "\n").replace("\\t", "\t");
            assert!(TABLE.iter().any(|r| r[0] == key), "no translation row for {key:?}");
            n += 1;
        }
        assert!(n > 50, "found only {n} tr() calls");
    }

    #[test]
    fn lookup_and_fallback() {
        set(2); // 简体中文
        assert_eq!(tr("Dashboard"), "仪表盘");
        assert_eq!(f(tr("Updated to {0}"), &["v1.2.3"]), "已更新到 v1.2.3");
        set(4); // Français
        assert_eq!(tr("Exit"), "Quitter");
        set(1); // English
        assert_eq!(tr("Exit"), "Exit");
    }
}
