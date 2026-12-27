import Foundation
import Security

enum Bindings {
    private static func query(_ name: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "cn.rinai.karas.mygo.bindings",
         kSecAttrAccount as String: name,
         kSecAttrSynchronizable as String: false]
    }

    static func get(_ name: String) -> String? {
        var request = query(name)
        request[kSecReturnData as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(request as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func put(_ name: String, value: String) -> Bool {
        let request = query(name)
        let attrs: [String: Any] = [kSecValueData as String: Data(value.utf8),
                                    kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly]
        let status = SecItemUpdate(request as CFDictionary, attrs as CFDictionary)
        if status != errSecItemNotFound { return status == errSecSuccess }
        return SecItemAdd(request.merging(attrs) { _, new in new } as CFDictionary, nil) == errSecSuccess
    }

    static func remove(_ name: String) -> Bool {
        let status = SecItemDelete(query(name) as CFDictionary)
        return status == errSecSuccess || status == errSecItemNotFound
    }
}
