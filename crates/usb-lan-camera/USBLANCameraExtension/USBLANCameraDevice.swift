import CoreMediaIO
import Foundation
import os.log

private let deviceLogger = Logger(subsystem: "com.usb-lan.camera", category: "Device")

/// Device source for the virtual camera
class USBLANCameraDeviceSource: NSObject, CMIOExtensionDeviceSource {

    private(set) var device: CMIOExtensionDevice!
    private var streamSource: USBLANCameraStreamSource!

    init(localizedName: String) {
        super.init()

        let deviceID = UUID()
        streamSource = USBLANCameraStreamSource(localizedName: "USB-LAN Video", deviceID: deviceID)

        device = CMIOExtensionDevice(
            localizedName: localizedName,
            deviceID: deviceID,
            legacyDeviceID: nil,
            source: self
        )

        do {
            try device.addStream(streamSource.stream)
            deviceLogger.info("Stream added to device")
        } catch {
            deviceLogger.error("Failed to add stream: \(error.localizedDescription)")
        }
    }

    var availableProperties: Set<CMIOExtensionProperty> {
        return [.deviceTransportType, .deviceModel]
    }

    func deviceProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionDeviceProperties {
        let deviceProperties = CMIOExtensionDeviceProperties(dictionary: [:])
        if properties.contains(.deviceTransportType) {
            deviceProperties.transportType = kIOAudioDeviceTransportTypeNetwork
        }
        if properties.contains(.deviceModel) {
            deviceProperties.model = "USB-LAN Virtual Camera"
        }
        return deviceProperties
    }

    func setDeviceProperties(_ deviceProperties: CMIOExtensionDeviceProperties) throws {
        // Read-only device
    }

    /// Start streaming from the server
    func startStreaming(host: String, port: UInt16) {
        streamSource.connect(host: host, port: port)
    }

    /// Stop streaming
    func stopStreaming() {
        streamSource.disconnect()
    }
}
