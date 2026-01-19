import CoreMediaIO
import Foundation
import os.log

let logger = Logger(subsystem: "com.usb-lan.camera", category: "Provider")

/// Main entry point for the Camera Extension
class USBLANCameraProviderSource: NSObject, CMIOExtensionProviderSource {

    private(set) var provider: CMIOExtensionProvider!
    private var deviceSource: USBLANCameraDeviceSource!

    init(clientQueue: DispatchQueue?) {
        super.init()

        provider = CMIOExtensionProvider(source: self, clientQueue: clientQueue)
        deviceSource = USBLANCameraDeviceSource(localizedName: "USB-LAN Camera")

        do {
            try provider.addDevice(deviceSource.device)
            logger.info("USB-LAN Camera device added to provider")
        } catch {
            logger.error("Failed to add device: \(error.localizedDescription)")
        }
    }

    func connect(to client: CMIOExtensionClient) throws {
        logger.info("Client connected")
    }

    func disconnect(from client: CMIOExtensionClient) {
        logger.info("Client disconnected")
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        return [.providerManufacturer]
    }

    func providerProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionProviderProperties {
        let providerProperties = CMIOExtensionProviderProperties(dictionary: [:])
        if properties.contains(.providerManufacturer) {
            providerProperties.manufacturer = "USB-LAN"
        }
        return providerProperties
    }

    func setProviderProperties(_ providerProperties: CMIOExtensionProviderProperties) throws {
        // Read-only provider
    }
}

/// The main Camera Extension class
@main
class USBLANCameraExtension: NSObject, CMIOExtensionProviderSource {

    private var providerSource: USBLANCameraProviderSource!

    override init() {
        super.init()
    }

    static func main() {
        let providerSource = USBLANCameraProviderSource(clientQueue: nil)
        CMIOExtensionProvider.startService(provider: providerSource.provider)
        CFRunLoopRun()
    }

    func connect(to client: CMIOExtensionClient) throws {
        // Handled by provider source
    }

    func disconnect(from client: CMIOExtensionClient) {
        // Handled by provider source
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        return []
    }

    func providerProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionProviderProperties {
        return CMIOExtensionProviderProperties(dictionary: [:])
    }

    func setProviderProperties(_ providerProperties: CMIOExtensionProviderProperties) throws {
        // Read-only
    }
}
