// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import java.util.Map;

/**
 * Traditional Chinese (`zh-Hant`), Japanese (`ja`), and Korean (`ko`) translations
 * split into a dedicated module so every file stays cleanly under the 400-line ceiling.
 */
final class FlxStringsExtra {
    private FlxStringsExtra() { }

    static void initZhtJaKo(
        Map<String, String> en,
        Map<String, String> zh,
        Map<String, String> zht,
        Map<String, String> ja,
        Map<String, String> ko
    ) {
        zht.putAll(zh);
        p(zht, "tab.home", "\u9996\u9801");
        p(zht, "tab.nodes", "\u4EE3\u7406");
        p(zht, "tab.mesh", "\u7D44\u7DB2");
        p(zht, "tab.feedback", "\u56DE\u994B");
        p(zht, "tab.settings", "\u8A2D\u5B9A");
        p(zht, "common.back", "\u8FD4\u56DE");
        p(zht, "common.delete", "\u522A\u9664");
        p(zht, "common.save", "\u5132\u5B58");
        p(zht, "common.copy", "\u8907\u88FD");
        p(zht, "common.self", "\u672C\u6A5F");
        p(zht, "common.online", "\u5728\u7DDA");
        p(zht, "common.disabled", "\u5DF2\u505C\u7528");
        p(zht, "common.enabled", "\u5DF2\u958B\u555F");
        p(zht, "home.nodes_rules", "\u7BC0\u9EDE\u8207\u898F\u5247");
        p(zht, "home.manage_mesh", "\u7BA1\u7406\u7D44\u7DB2");
        p(zht, "home.proxy_on", "\u4EE3\u7406\u5DF2\u958B\u555F");
        p(zht, "home.proxy_off", "\u4EE3\u7406\u5DF2\u95DC\u9589");
        p(zht, "home.cell_mode", "\u4EE3\u7406\u6A21\u5F0F");
        p(zht, "home.cell_scope", "\u51FA\u53E3\u7BC4\u570D");
        p(zht, "home.cell_strategy", "\u7BC0\u9EDE\u7B56\u7565");
        p(zht, "home.cell_exit", "\u76EE\u524D\u51FA\u53E3\u7BC0\u9EDE");
        p(zht, "home.ping", "\u5168\u90E8\u6E2C\u901F");
        p(zht, "proxy.sub_nodes", "\u7BC0\u9EDE");
        p(zht, "proxy.sub_rules", "\u898F\u5247");
        p(zht, "nodes.title", "\u65B0\u589E\u8A02\u95B1\u6216\u7BC0\u9EDE");
        p(zht, "nodes.filter_all", "\u5168\u90E8\u8A02\u95B1");
        p(zht, "nodes.sort_default", "\u9810\u8A2D\u6392\u5E8F");
        p(zht, "nodes.search_hint", "\u641C\u5C0B\u8A02\u95B1\u6216\u7BC0\u9EDE...");
        p(zht, "nodes.default_sub", "\u9810\u8A2D\u8A02\u95B1");
        p(zht, "rules.group_default", "\u9810\u8A2D\u898F\u5247");
        p(zht, "rules.search_hint", "\u641C\u5C0B\u898F\u5247\u3001\u5730\u5740\u3001\u61C9\u7528\u6216\u7BC0\u9EDE...");
        p(zht, "rules.final_title", "\u515C\u5E95\u898F\u5247");
        p(zht, "mesh.default_lan", "\u9810\u8A2D\u5340\u57DF\u7DB2\u8DEF");
        p(zht, "mesh.all_devices", "\u5168\u90E8\u88DD\u7F6E");
        p(zht, "mesh.search_hint", "\u641C\u5C0B\u88DD\u7F6E\u540D\u7A31\u6216 IP...");
        p(zht, "mesh.only_self", "\u76EE\u524D\u5340\u57DF\u7DB2\u8DEF\u50C5\u6709\u672C\u6A5F");
        p(zht, "mesh.pair_new", "\u914D\u5C0D\u65B0\u88DD\u7F6E");
        p(zht, "mesh.enter_code", "\u8F38\u5165\u914D\u5C0D\u78BC");
        p(zht, "settings.title", "\u8A2D\u5B9A");
        p(zht, "settings.general", "\u4E00\u822C");
        p(zht, "settings.open_access", "\u958B\u653E\u63A5\u5165");
        p(zht, "settings.permissions", "\u7CFB\u7D71\u6B0A\u9650");
        p(zht, "settings.logs", "\u64CD\u4F5C\u65E5\u8A8C");
        p(zht, "settings.advanced", "\u9032\u968E");
        p(zht, "settings.about", "\u95DC\u65BC");
        p(zht, "settings.sec_appearance", "\u5916\u89C0\u8207\u8A9E\u8A00");
        p(zht, "settings.sec_startup", "\u555F\u52D5\u8207\u66F4\u65B0");
        p(zht, "settings.theme", "\u5916\u89C0");
        p(zht, "settings.theme_system", "\u7CFB\u7D71");
        p(zht, "settings.theme_light", "\u6DFA\u8272");
        p(zht, "settings.theme_dark", "\u6DF1\u8272");
        p(zht, "settings.language", "\u8A9E\u8A00");
        p(zht, "fb.title", "\u554F\u984C\u56DE\u994B");
        p(zht, "fb.submit_btn", "\u63D0\u4EA4\u56DE\u994B");

        ja.putAll(en);
        p(ja, "tab.home", "\u30DB\u30FC\u30E0");
        p(ja, "tab.nodes", "\u30D7\u30ED\u30AD\u30B7");
        p(ja, "tab.mesh", "\u30E1\u30C3\u30B7\u30E5");
        p(ja, "tab.feedback", "\u30D5\u30A3\u30FC\u30C9\u30D0\u30C3\u30AF");
        p(ja, "tab.settings", "\u8A2D\u5B9A");
        p(ja, "common.back", "\u623B\u308B");
        p(ja, "common.save", "\u4FDD\u5B58");
        p(ja, "common.copy", "\u30B3\u30D4\u30FC");
        p(ja, "common.self", "\u3053\u306E\u7AEF\u672B");
        p(ja, "common.online", "\u30AA\u30F3\u30E9\u30A4\u30F3");
        p(ja, "common.disabled", "\u30AA\u30D5");
        p(ja, "common.enabled", "\u6709\u52B9");
        p(ja, "home.proxy_sec", "\u30D7\u30ED\u30AD\u30B7");
        p(ja, "home.mesh_sec", "\u30E1\u30C3\u30B7\u30E5");
        p(ja, "home.nodes_rules", "\u30CE\u30FC\u30C9\u3068\u30EB\u30FC\u30EB");
        p(ja, "home.manage_mesh", "\u30E1\u30C3\u30B7\u30E5\u7BA1\u7406");
        p(ja, "home.proxy_on", "\u30D7\u30ED\u30AD\u30B7\u6709\u52B9");
        p(ja, "home.proxy_off", "\u30D7\u30ED\u30AD\u30B7\u30AA\u30D5");
        p(ja, "home.cell_mode", "\u30E2\u30FC\u30C9");
        p(ja, "home.cell_scope", "\u51FA\u53E3\u7BC4\u56F2");
        p(ja, "home.cell_strategy", "\u30CE\u30FC\u30C9\u6226\u7565");
        p(ja, "home.cell_exit", "\u73FE\u5728\u306E\u51FA\u53E3");
        p(ja, "home.ping", "\u4E00\u62EC\u8A08\u6E2C");
        p(ja, "proxy.sub_nodes", "\u30CE\u30FC\u30C9");
        p(ja, "proxy.sub_rules", "\u30EB\u30FC\u30EB");
        p(ja, "nodes.filter_all", "\u3059\u3079\u3066");
        p(ja, "nodes.sort_default", "\u6A19\u6E96\u9806");
        p(ja, "rules.group_default", "\u6A19\u6E96\u30EB\u30FC\u30EB");
        p(ja, "rules.final_title", "\u30D5\u30A9\u30FC\u30EB\u30D0\u30C3\u30AF");
        p(ja, "mesh.all_devices", "\u3059\u3079\u3066\u306E\u7AEF\u672B");
        p(ja, "mesh.pair_new", "\u65B0\u898F\u30DA\u30A2\u30EA\u30F3\u30B0");
        p(ja, "mesh.enter_code", "\u30B3\u30FC\u30C9\u5165\u529B");
        p(ja, "settings.title", "\u8A2D\u5B9A");
        p(ja, "settings.general", "\u4E00\u822C");
        p(ja, "settings.open_access", "\u30AA\u30FC\u30D7\u30F3\u63A5\u7D9A");
        p(ja, "settings.permissions", "\u30B7\u30B9\u30C6\u30E0\u6A29\u9650");
        p(ja, "settings.logs", "\u64CD\u4F5C\u30ED\u30B0");
        p(ja, "settings.advanced", "\u8A73\u7D30");
        p(ja, "settings.about", "\u3053\u306E\u30A2\u30D7\u30EA\u306B\u3064\u3044\u3066");
        p(ja, "settings.theme", "\u5916\u89B3");
        p(ja, "settings.theme_system", "\u30B7\u30B9\u30C6\u30E0");
        p(ja, "settings.theme_light", "\u30E9\u30A4\u30C8");
        p(ja, "settings.theme_dark", "\u30C0\u30FC\u30AF");
        p(ja, "settings.language", "\u8A00\u8A9E");
        p(ja, "fb.title", "\u30D5\u30A3\u30FC\u30C9\u30D0\u30C3\u30AF");
        p(ja, "fb.submit_btn", "\u9001\u4FE1");

        ko.putAll(en);
        p(ko, "tab.home", "\uD648");
        p(ko, "tab.nodes", "\uD504\uB85D\uC2DC");
        p(ko, "tab.mesh", "\uBA54\uC2DC");
        p(ko, "tab.feedback", "\uD53C\uB4DC\uBC31");
        p(ko, "tab.settings", "\uC124\uC815");
        p(ko, "common.back", "\uB4A4\uB85C");
        p(ko, "common.save", "\uC800\uC7A5");
        p(ko, "common.copy", "\uBCF5\uC0AC");
        p(ko, "common.self", "\uC774 \uAE30\uAE30");
        p(ko, "common.online", "\uC628\uB77C\uC778");
        p(ko, "common.disabled", "\uAEBC\uC9D0");
        p(ko, "common.enabled", "\uCF1C\uC9D0");
        p(ko, "home.proxy_sec", "\uD504\uB85D\uC2DC");
        p(ko, "home.mesh_sec", "\uBA54\uC2DC");
        p(ko, "home.nodes_rules", "\uB178\uB4DC \uBC0F \uADDC\uCE59");
        p(ko, "home.manage_mesh", "\uBA54\uC2DC \uAD00\uB9AC");
        p(ko, "home.proxy_on", "\uD504\uB85D\uC2DC \uCF1C\uC9D0");
        p(ko, "home.proxy_off", "\uD504\uB85D\uC2DC \uAEBC\uC9D0");
        p(ko, "home.cell_mode", "\uD504\uB85D\uC2DC \uBAA8\uB4DC");
        p(ko, "home.cell_scope", "\uCD9C\uAD6C \uBC94\uC704");
        p(ko, "home.cell_strategy", "\uB178\uB4DC \uC804\uB7B5");
        p(ko, "home.cell_exit", "\uD604\uC7AC \uCD9C\uAD6C");
        p(ko, "home.ping", "\uC804\uCCB4 \uCE21\uC815");
        p(ko, "proxy.sub_nodes", "\uB178\uB4DC");
        p(ko, "proxy.sub_rules", "\uADDC\uCE59");
        p(ko, "nodes.filter_all", "\uC804\uCCB4 \uAD6C\uB3C5");
        p(ko, "nodes.sort_default", "\uAE30\uBCF8 \uC815\uB82C");
        p(ko, "rules.group_default", "\uAE30\uBCF8 \uADDC\uCE59");
        p(ko, "rules.final_title", "\uAE30\uBCF8 \uB300\uCCB4 \uADDC\uCE59");
        p(ko, "mesh.all_devices", "\uC804\uCCB4 \uAE30\uAE30");
        p(ko, "mesh.pair_new", "\uC0C8 \uAE30\uAE30 \uD398\uC5B4\uB9C1");
        p(ko, "mesh.enter_code", "\uCF54\uB4DC \uC785\uB825");
        p(ko, "settings.title", "\uC124\uC815");
        p(ko, "settings.general", "\uC77C\uBC18");
        p(ko, "settings.open_access", "\uC624\uD508 \uC561\uC138\uC2A4");
        p(ko, "settings.permissions", "\uC2DC\uC2A4\uD15C \uAD8C\uD55C");
        p(ko, "settings.logs", "\uC791\uC5C5 \uB85C\uADF8");
        p(ko, "settings.advanced", "\uACE0\uAE09");
        p(ko, "settings.about", "\uC815\uBCF4");
        p(ko, "settings.theme", "\uD14C\uB9C8");
        p(ko, "settings.theme_system", "\uC2DC\uC2A4\uD15C");
        p(ko, "settings.theme_light", "\uB77C\uC774\uD2B8");
        p(ko, "settings.theme_dark", "\uB2E4\uD06C");
        p(ko, "settings.language", "\uC5B8\uC5B4");
        p(ko, "fb.title", "\uD53C\uB4DC\uBC31");
        p(ko, "fb.submit_btn", "\uD53C\uB4DC\uBC31 \uBCF4\uB0B4\uAE30");
    }

    private static void p(Map<String, String> m, String k, String v) { m.put(k, v); }
}
