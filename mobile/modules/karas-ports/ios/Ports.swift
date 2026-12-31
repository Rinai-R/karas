import Compression
import Foundation
import Network

/// Ports of the phone's own 127.0.0.1, and the connections to them.
final class Ports: @unchecked Sendable {
  private static let piece = 32 * 1024

  private final class Connection {
    let line: NWConnection
    // What comes from the computer is compressed, without the header of zlib.
    let inflater = UnsafeMutablePointer<compression_stream>.allocate(capacity: 1)

    init(_ line: NWConnection) {
      self.line = line
      compression_stream_init(inflater, COMPRESSION_STREAM_DECODE, COMPRESSION_ZLIB)
    }

    deinit {
      compression_stream_destroy(inflater)
      inflater.deallocate()
    }

    func inflate(_ bytes: Data) -> Data {
      var inflated = Data()
      var room = [UInt8](repeating: 0, count: Ports.piece)
      bytes.withUnsafeBytes { from in
        guard let start = from.bindMemory(to: UInt8.self).baseAddress else { return }
        inflater.pointee.src_ptr = start
        inflater.pointee.src_size = from.count
        var status = COMPRESSION_STATUS_OK
        repeat {
          let length = room.withUnsafeMutableBufferPointer { to in
            inflater.pointee.dst_ptr = to.baseAddress!
            inflater.pointee.dst_size = to.count
            status = compression_stream_process(inflater, 0)
            return to.count - inflater.pointee.dst_size
          }
          inflated.append(contentsOf: room[..<length])
          if length == 0 && inflater.pointee.src_size == 0 { break }
        } while status == COMPRESSION_STATUS_OK
          && (inflater.pointee.src_size > 0 || inflater.pointee.dst_size == 0)
      }
      return inflated
    }
  }

  /// All of this is only touched here.
  private let queue = DispatchQueue(label: "dev.karas.ports")
  private var listeners: [Int: NWListener] = [:]
  private var connections: [Int: Connection] = [:]
  private var last = 0
  private let connected: (_ port: Int, _ id: Int) -> Void

  init(connected: @escaping (_ port: Int, _ id: Int) -> Void) {
    self.connected = connected
  }

  /// Listens on `wanted`, or on any other port if that isn't free.
  func listen(_ wanted: Int, done: @escaping (Result<Int, Error>) -> Void) {
    queue.async {
      self.open(wanted) { opened in
        if case .failure = opened, wanted != 0 {
          self.open(0, done: done)
        } else {
          done(opened)
        }
      }
    }
  }

  private func open(_ wanted: Int, done: @escaping (Result<Int, Error>) -> Void) {
    let options = NWParameters.tcp
    options.allowLocalEndpointReuse = true
    (options.defaultProtocolStack.transportProtocol as? NWProtocolTCP.Options)?.noDelay = true
    let port = NWEndpoint.Port(rawValue: UInt16(clamping: wanted)) ?? .any
    options.requiredLocalEndpoint = .hostPort(host: .ipv4(.loopback), port: port)
    let listener: NWListener
    do {
      listener = try NWListener(using: options)
    } catch {
      return done(.failure(error))
    }
    var told = false
    listener.newConnectionHandler = { [weak self, weak listener] line in
      guard let self, let port = listener?.port else { return line.cancel() }
      self.last += 1
      let id = self.last
      self.connections[id] = Connection(line)
      line.start(queue: self.queue)
      self.connected(Int(port.rawValue), id)
    }
    listener.stateUpdateHandler = { [weak self, weak listener] state in
      guard let self, let listener else { return }
      switch state {
      case .ready where !told:
        told = true
        let port = Int(listener.port?.rawValue ?? 0)
        self.listeners[port] = listener
        done(.success(port))
      case .failed(let error):
        listener.cancel()
        if !told {
          told = true
          return done(.failure(error))
        }
        // iOS takes the ports of an app that slept. The page that is open is still at this one.
        let port = self.listeners.first { $0.value === listener }?.key
        if let port {
          self.queue.asyncAfter(deadline: .now() + 0.5) {
            guard self.listeners[port] === listener else { return }
            self.open(port) { _ in }
          }
        }
      default:
        break
      }
    }
    listener.start(queue: queue)
  }

  func unlisten(_ port: Int) {
    queue.async { self.listeners.removeValue(forKey: port)?.cancel() }
  }

  /// What the web view says next. Nothing once it is done.
  func read(_ id: Int, done: @escaping (Data?) -> Void) {
    queue.async {
      guard let connection = self.connections[id] else { return done(nil) }
      connection.line.receive(minimumIncompleteLength: 1, maximumLength: Ports.piece) { bytes, _, _, _ in
        done(bytes.flatMap { $0.isEmpty ? nil : $0 })
      }
    }
  }

  /// Gives the web view what was said, and is done once it has taken it.
  func write(_ id: Int, _ bytes: Data, done: @escaping () -> Void) {
    queue.async {
      guard let connection = self.connections[id] else { return done() }
      let inflated = connection.inflate(bytes)
      // An error is told by `read`.
      connection.line.send(content: inflated, completion: .contentProcessed { _ in done() })
    }
  }

  func close(_ id: Int) {
    queue.async { self.connections.removeValue(forKey: id)?.line.cancel() }
  }

  func closeAll() {
    queue.async {
      self.listeners.values.forEach { $0.cancel() }
      self.connections.values.forEach { $0.line.cancel() }
      self.listeners = [:]
      self.connections = [:]
    }
  }
}
