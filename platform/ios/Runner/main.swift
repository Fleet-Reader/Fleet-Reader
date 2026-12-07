// SPDX-License-Identifier: GPL-2.0-or-later
import BackgroundTasks
import UIKit
import UserNotifications

@_silgen_name("day_main") private func day_main()
@_silgen_name("fleet_ios_begin") private func begin(_ flush: Bool) -> UInt64
@_silgen_name("fleet_ios_expire") private func expire(_ flush: Bool, _ token: UInt64)
@_silgen_name("fleet_ios_execute") private func execute(_ flush: Bool, _ token: UInt64) -> Bool
@_silgen_name("fleet_ios_schedule_event") private func scheduleEvent(_ errorCode: Int64)

private let intervalKey = "fleet.refresh.interval"
private let identifier = Bundle.main.bundleIdentifier! + ".publisher-refresh"
private let work = DispatchQueue(label: "app.fleet-reader.background", qos: .utility, attributes: .concurrent)
private var refreshToken: UInt64?
private var statusTask: (id: UIBackgroundTaskIdentifier, token: UInt64)?
private var latestBadge: UInt32?

@MainActor private func submitRefresh(_ seconds: Int) {
    guard seconds > 0 else { return }
    let request = BGAppRefreshTaskRequest(identifier: identifier)
    request.earliestBeginDate = Date(timeIntervalSinceNow: TimeInterval(seconds))
    do {
        try BGTaskScheduler.shared.submit(request)
        work.async { scheduleEvent(0) }
    } catch {
        let code = Int64((error as NSError).code)
        work.async { scheduleEvent(code) }
    }
}

@MainActor private func finishFlush(_ token: UInt64) {
    guard let assertion = statusTask, assertion.token == token else { return }
    statusTask = nil
    UIApplication.shared.endBackgroundTask(assertion.id)
}

@MainActor private func flushWhenLeaving() {
    guard statusTask == nil else { return }
    let token = begin(true)
    let assertion = UIApplication.shared.beginBackgroundTask(withName: "FleetReader.Sync") {
        expire(true, token)
        finishFlush(token)
    }
    guard assertion != .invalid else { return }
    statusTask = (assertion, token)
    work.async {
        _ = execute(true, token)
        DispatchQueue.main.async { finishFlush(token) }
    }
}

// BGTaskScheduler delivers this task on the explicitly registered main queue. Only its
// cancellation token crosses to the worker. All accesses to the task are main-actor isolated.
private final class RefreshDelivery: @unchecked Sendable {
    private let task: BGTask
    @MainActor private var completed = false

    init(_ task: BGTask) { self.task = task }

    @MainActor func start() {
        let interval = UserDefaults.standard.integer(forKey: intervalKey)
        guard interval > 0 else { task.setTaskCompleted(success: true); return }
        submitRefresh(interval)
        let token = begin(false)
        refreshToken = token
        task.expirationHandler = {
            expire(false, token)
            DispatchQueue.main.async { self.finish(token, success: false) }
        }
        work.async {
            let success = execute(false, token)
            DispatchQueue.main.async { self.finish(token, success: success) }
        }
    }

    @MainActor private func finish(_ token: UInt64, success: Bool) {
        guard !completed else { return }
        completed = true
        if refreshToken == token { refreshToken = nil }
        task.expirationHandler = nil
        task.setTaskCompleted(success: success)
    }
}

@_cdecl("fleet_ios_register")
@MainActor func registerRefresh() {
    let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: .main) { task in
        let delivery = RefreshDelivery(task)
        MainActor.assumeIsolated { delivery.start() }
    }
    if !registered { work.async { scheduleEvent(-1) } }
    _ = NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification,
                                                object: nil, queue: .main) { _ in
        MainActor.assumeIsolated { flushWhenLeaving() }
    }
}

@_cdecl("fleet_ios_schedule")
func scheduleRefresh(_ seconds: UInt64) {
    DispatchQueue.main.async {
        let defaults = UserDefaults.standard
        let interval = Int(seconds)
        let changed = defaults.integer(forKey: intervalKey) != interval
        defaults.set(interval, forKey: intervalKey)
        if seconds == 0 {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
            if let token = refreshToken { expire(false, token) }
        } else if changed { submitRefresh(interval) }
        else {
            BGTaskScheduler.shared.getPendingTaskRequests { requests in
                let queued = requests.contains { $0.identifier == identifier }
                DispatchQueue.main.async {
                    guard UserDefaults.standard.integer(forKey: intervalKey) == interval, !queued else { return }
                    submitRefresh(interval)
                }
            }
        }
    }
}

@MainActor private func applyBadge(_ count: UInt32) {
    if #available(iOS 16, *) {
        UNUserNotificationCenter.current().setBadgeCount(Int(count)) { _ in }
    } else { UIApplication.shared.applicationIconBadgeNumber = Int(count) }
}

@_cdecl("fleet_ios_badge")
func setBadge(_ count: UInt32) {
    DispatchQueue.main.async {
        latestBadge = count
        applyBadge(count)
    }
}

@_cdecl("fleet_ios_badge_permission")
func authorizeBadge() {
    UNUserNotificationCenter.current().requestAuthorization(options: [.badge]) { allowed, _ in
        if allowed {
            DispatchQueue.main.async { if let count = latestBadge { applyBadge(count) } }
        }
    }
}

day_main()
