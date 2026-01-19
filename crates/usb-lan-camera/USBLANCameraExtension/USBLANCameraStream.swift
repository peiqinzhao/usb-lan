import CoreMediaIO
import CoreVideo
import Foundation
import os.log
import Network

private let streamLogger = Logger(subsystem: "com.usb-lan.camera", category: "Stream")

/// Stream source that receives video frames from the USB-LAN server
class USBLANCameraStreamSource: NSObject, CMIOExtensionStreamSource {

    private(set) var stream: CMIOExtensionStream!

    private let deviceID: UUID
    private var connection: NWConnection?
    private var isConnected = false

    private var _streamingClients = Set<CMIOExtensionClient>()
    private var _streamingClientsLock = NSLock()

    // Video format
    private let width: Int32 = 1280
    private let height: Int32 = 720
    private let frameRate: Int = 30

    // Frame timing
    private var sequenceNumber: UInt64 = 0
    private var lastFrameTime: CMTime = .zero
    private let frameDuration: CMTime

    // Frame buffer for generating test pattern
    private var frameBuffer: CVPixelBuffer?

    init(localizedName: String, deviceID: UUID) {
        self.deviceID = deviceID
        self.frameDuration = CMTime(value: 1, timescale: CMTimeScale(frameRate))

        super.init()

        // Define the video format
        let formatDescription = createFormatDescription()

        stream = CMIOExtensionStream(
            localizedName: localizedName,
            streamID: UUID(),
            direction: .source,
            clockType: .hostTime,
            source: self
        )

        streamLogger.info("Stream initialized: \(self.width)x\(self.height) @ \(self.frameRate)fps")
    }

    private func createFormatDescription() -> CMFormatDescription? {
        var formatDescription: CMFormatDescription?
        let status = CMVideoFormatDescriptionCreate(
            allocator: kCFAllocatorDefault,
            codecType: kCVPixelFormatType_32BGRA,
            width: width,
            height: height,
            extensions: nil,
            formatDescriptionOut: &formatDescription
        )
        if status != noErr {
            streamLogger.error("Failed to create format description: \(status)")
        }
        return formatDescription
    }

    var formats: [CMIOExtensionStreamFormat] {
        guard let formatDescription = createFormatDescription() else {
            return []
        }

        let format = CMIOExtensionStreamFormat(
            formatDescription: formatDescription,
            maxFrameDuration: frameDuration,
            minFrameDuration: frameDuration,
            validFrameDurations: nil
        )
        return [format]
    }

    var activeFormatIndex: Int = 0

    var availableProperties: Set<CMIOExtensionProperty> {
        return [.streamActiveFormatIndex, .streamFrameDuration]
    }

    func streamProperties(forProperties properties: Set<CMIOExtensionProperty>) throws -> CMIOExtensionStreamProperties {
        let streamProperties = CMIOExtensionStreamProperties(dictionary: [:])
        if properties.contains(.streamActiveFormatIndex) {
            streamProperties.activeFormatIndex = 0
        }
        if properties.contains(.streamFrameDuration) {
            streamProperties.frameDuration = frameDuration
        }
        return streamProperties
    }

    func setStreamProperties(_ streamProperties: CMIOExtensionStreamProperties) throws {
        if let index = streamProperties.activeFormatIndex {
            activeFormatIndex = index
        }
    }

    func authorizedToStartStream(for client: CMIOExtensionClient) -> Bool {
        return true
    }

    func startStream() throws {
        streamLogger.info("Starting stream")
        startFrameGeneration()
    }

    func stopStream() throws {
        streamLogger.info("Stopping stream")
        stopFrameGeneration()
    }

    // MARK: - Network Connection

    func connect(host: String, port: UInt16) {
        streamLogger.info("Connecting to \(host):\(port)")

        let endpoint = NWEndpoint.hostPort(host: NWEndpoint.Host(host), port: NWEndpoint.Port(rawValue: port)!)
        connection = NWConnection(to: endpoint, using: .tcp)

        connection?.stateUpdateHandler = { [weak self] state in
            switch state {
            case .ready:
                streamLogger.info("Connected to server")
                self?.isConnected = true
                self?.startReceiving()
            case .failed(let error):
                streamLogger.error("Connection failed: \(error.localizedDescription)")
                self?.isConnected = false
            case .cancelled:
                streamLogger.info("Connection cancelled")
                self?.isConnected = false
            default:
                break
            }
        }

        connection?.start(queue: .global(qos: .userInteractive))
    }

    func disconnect() {
        connection?.cancel()
        connection = nil
        isConnected = false
    }

    private func startReceiving() {
        receiveFrame()
    }

    private func receiveFrame() {
        guard let connection = connection, isConnected else { return }

        // Read frame length (4 bytes)
        connection.receive(minimumIncompleteLength: 4, maximumLength: 4) { [weak self] data, _, _, error in
            guard let self = self else { return }

            if let error = error {
                streamLogger.error("Receive error: \(error.localizedDescription)")
                return
            }

            guard let data = data, data.count == 4 else {
                self.receiveFrame()
                return
            }

            let length = data.withUnsafeBytes { $0.load(as: UInt32.self).bigEndian }

            // Read frame data
            connection.receive(minimumIncompleteLength: Int(length), maximumLength: Int(length)) { [weak self] frameData, _, _, error in
                guard let self = self else { return }

                if let frameData = frameData {
                    self.processReceivedFrame(frameData)
                }

                // Continue receiving
                self.receiveFrame()
            }
        }
    }

    private func processReceivedFrame(_ data: Data) {
        // Parse frame header (17 bytes minimum)
        guard data.count >= 17 else { return }

        // Skip message type byte if present
        let offset = data[0] == 0x26 ? 1 : 0

        // Timestamp (8 bytes), width (2), height (2), format (1), length (4)
        let frameData = data.dropFirst(offset)
        guard frameData.count >= 17 else { return }

        // let timestamp = frameData.withUnsafeBytes { $0.load(fromByteOffset: 0, as: UInt64.self).bigEndian }
        // let width = frameData.withUnsafeBytes { $0.load(fromByteOffset: 8, as: UInt16.self).bigEndian }
        // let height = frameData.withUnsafeBytes { $0.load(fromByteOffset: 10, as: UInt16.self).bigEndian }
        let format = frameData[12]
        let jpegLength = frameData.withUnsafeBytes { $0.load(fromByteOffset: 13, as: UInt32.self).bigEndian }

        guard frameData.count >= 17 + Int(jpegLength) else { return }

        let jpegData = frameData.dropFirst(17).prefix(Int(jpegLength))

        // Decode MJPEG if format is 0 (MJPEG)
        if format == 0 {
            if let pixelBuffer = decodeJPEG(Data(jpegData)) {
                deliverFrame(pixelBuffer: pixelBuffer)
            }
        }
    }

    private func decodeJPEG(_ data: Data) -> CVPixelBuffer? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            return nil
        }

        var pixelBuffer: CVPixelBuffer?
        let attrs: [String: Any] = [
            kCVPixelBufferCGImageCompatibilityKey as String: true,
            kCVPixelBufferCGBitmapContextCompatibilityKey as String: true
        ]

        let status = CVPixelBufferCreate(
            kCFAllocatorDefault,
            cgImage.width,
            cgImage.height,
            kCVPixelFormatType_32BGRA,
            attrs as CFDictionary,
            &pixelBuffer
        )

        guard status == kCVReturnSuccess, let buffer = pixelBuffer else {
            return nil
        }

        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }

        guard let context = CGContext(
            data: CVPixelBufferGetBaseAddress(buffer),
            width: cgImage.width,
            height: cgImage.height,
            bitsPerComponent: 8,
            bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        ) else {
            return nil
        }

        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: cgImage.width, height: cgImage.height))
        return buffer
    }

    // MARK: - Frame Generation (Test Pattern)

    private var frameTimer: DispatchSourceTimer?

    private func startFrameGeneration() {
        // Generate frames at the specified rate
        frameTimer = DispatchSource.makeTimerSource(queue: .global(qos: .userInteractive))
        frameTimer?.schedule(deadline: .now(), repeating: .milliseconds(1000 / frameRate))
        frameTimer?.setEventHandler { [weak self] in
            self?.generateAndDeliverFrame()
        }
        frameTimer?.resume()
    }

    private func stopFrameGeneration() {
        frameTimer?.cancel()
        frameTimer = nil
    }

    private func generateAndDeliverFrame() {
        // If connected, frames come from the network
        if isConnected { return }

        // Generate a test pattern
        guard let pixelBuffer = createTestPatternBuffer() else { return }
        deliverFrame(pixelBuffer: pixelBuffer)
    }

    private func createTestPatternBuffer() -> CVPixelBuffer? {
        var pixelBuffer: CVPixelBuffer?
        let attrs: [String: Any] = [
            kCVPixelBufferCGImageCompatibilityKey as String: true,
            kCVPixelBufferCGBitmapContextCompatibilityKey as String: true,
            kCVPixelBufferIOSurfacePropertiesKey as String: [:]
        ]

        let status = CVPixelBufferCreate(
            kCFAllocatorDefault,
            Int(width),
            Int(height),
            kCVPixelFormatType_32BGRA,
            attrs as CFDictionary,
            &pixelBuffer
        )

        guard status == kCVReturnSuccess, let buffer = pixelBuffer else {
            return nil
        }

        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }

        guard let baseAddress = CVPixelBufferGetBaseAddress(buffer) else {
            return nil
        }

        let bytesPerRow = CVPixelBufferGetBytesPerRow(buffer)
        let pixels = baseAddress.assumingMemoryBound(to: UInt8.self)

        // Generate a simple color pattern that changes over time
        let time = UInt8(truncatingIfNeeded: sequenceNumber % 256)

        for y in 0..<Int(height) {
            for x in 0..<Int(width) {
                let offset = y * bytesPerRow + x * 4
                // BGRA format
                pixels[offset + 0] = UInt8((x + Int(time)) % 256) // Blue
                pixels[offset + 1] = UInt8((y + Int(time)) % 256) // Green
                pixels[offset + 2] = UInt8(128) // Red
                pixels[offset + 3] = 255 // Alpha
            }
        }

        return buffer
    }

    private func deliverFrame(pixelBuffer: CVPixelBuffer) {
        let hostTime = CMClockGetTime(CMClockGetHostTimeClock())

        var timing = CMSampleTimingInfo(
            duration: frameDuration,
            presentationTimeStamp: hostTime,
            decodeTimeStamp: .invalid
        )

        var formatDescription: CMFormatDescription?
        CMVideoFormatDescriptionCreateForImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pixelBuffer,
            formatDescriptionOut: &formatDescription
        )

        guard let formatDesc = formatDescription else { return }

        var sampleBuffer: CMSampleBuffer?
        CMSampleBufferCreateForImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pixelBuffer,
            dataReady: true,
            makeDataReadyCallback: nil,
            refcon: nil,
            formatDescription: formatDesc,
            sampleTiming: &timing,
            sampleBufferOut: &sampleBuffer
        )

        guard let buffer = sampleBuffer else { return }

        sequenceNumber += 1

        // Deliver to stream
        stream.send(
            buffer,
            discontinuity: [],
            hostTimeInNanoseconds: UInt64(hostTime.seconds * Double(NSEC_PER_SEC))
        )
    }
}
