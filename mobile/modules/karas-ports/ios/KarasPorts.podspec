Pod::Spec.new do |s|
  s.name = 'KarasPorts'
  s.version = '1.0.0'
  s.summary = "Ports of the phone's own 127.0.0.1"
  s.license = 'MIT'
  s.author = 'Karas'
  s.homepage = 'https://github.com/Rinai-R/karas'
  s.platforms = { :ios => '16.4' }
  s.swift_version = '5.9'
  s.source = { :path => '.' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.source_files = '*.swift'
end
