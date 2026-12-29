import QtQuick
import QtQuick.Window
import QuotaDisplay 1.0

Window {
    id: root
    visible: true
    color: "transparent"
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
    title: "Codex Quota Ball"
    x: 42
    y: 160

    // Single-axis width expansion (140x140 <-> 362x140): height is constant so the
    // static 128px orb is never clipped by a racing window-height Behavior mid-transition.
    // Collapsed 140x140 transparent right region already passes clicks through on Windows.
    width: root.expanded ? 362 : 140
    height: 140
    Behavior on width {
        NumberAnimation { duration: root.expanded ? 200 : 160; easing.type: root.expanded ? Easing.OutCubic : Easing.InCubic }
    }

    // Porcelain Instrument palette
    readonly property color surfaceOrbHi: "#F9FBF7"
    readonly property color surfaceOrbMid: "#EEF3EC"
    readonly property color surfaceOrbLo: "#DEE8DE"
    readonly property color panel: "#F4F7F2"
    readonly property color header: "#EBF1EA"
    readonly property color inset: "#E8F0E8"
    readonly property color highlight: "#FFFFFF"
    readonly property color borderOuter: "#7E9486"
    readonly property color borderPanel: "#C3D2C6"
    readonly property color borderDivider: "#D4DFD5"
    readonly property color borderDisabled: "#B4C5B8"
    readonly property color textPrimary: "#1C2E26"
    readonly property color textSecondary: "#52665B"
    readonly property color textMuted: "#5B6F64"
    readonly property color textAccent: "#247548"
    readonly property color textWarn: "#9B5A0C"
    readonly property color textDanger: "#AE3A34"
    readonly property color textOnSolid: "#F7FBF8"
    readonly property color disabledText: "#3D5147"
    readonly property color track: "#D3E0D5"
    readonly property color progressNormal: "#2E8B57"
    readonly property color progressWarn: "#A6640C"
    readonly property color progressLow: "#B84038"
    readonly property color progressError: "#667C6D"
    readonly property color shadow: "#526A5D"
    readonly property color btnPrimary: "#247548"
    readonly property color btnPrimaryHover: "#1C633D"
    readonly property color btnPrimaryPressed: "#165031"
    readonly property color btnDisabled: "#C6D6C9"
    readonly property color closeHover: "#E4ECE4"

    property string uiFont: Qt.platform.os === "osx" ? "PingFang SC" : "Microsoft YaHei UI"
    property string dataFont: Qt.platform.os === "osx" ? "SF Pro Display" : "Segoe UI"

    // Hover state machine inputs
    property bool expanded: false
    property bool isDragging: false
    property bool dragCooldown: false
    property bool pressActive: false
    property bool dragStarted: false
    property int pressX: 0
    property int pressY: 0

    function statusColor() {
        if (quota.readFailed) return root.progressError
        if (quota.remaining >= 60) return root.progressNormal
        if (quota.remaining >= 30) return root.progressWarn
        return root.progressLow
    }

    function percentColor() {
        return quota.readFailed ? root.textMuted :
               (quota.remaining < 30 ? root.textDanger :
                (quota.remaining < 60 ? root.textWarn : root.textAccent))
    }

    function anyHover() {
        return orbArea.containsMouse || (root.expanded && capsuleArea.containsMouse)
    }

    function beginHover() {
        if (isDragging || dragCooldown || quota.detailsOpen) return
        collapseTimer.stop()
        expandTimer.start()
    }

    function endHover() {
        if (pressActive && dragStarted) handleRelease()
        expandTimer.stop()
        if (anyHover()) return
        collapseTimer.start()
    }

    function handlePress(mouse) {
        pressActive = true
        dragStarted = false
        pressX = mouse.x
        pressY = mouse.y
        expandTimer.stop()
        collapseTimer.stop()
    }

    function handleMove(mouse) {
        if (!pressActive || dragStarted || isDragging) return
        if (!(mouse.buttons & Qt.LeftButton)) {
            handleRelease()
            return
        }
        var dx = mouse.x - pressX
        var dy = mouse.y - pressY
        if (dx * dx + dy * dy >= 16) {
            dragStarted = true
            isDragging = true
            root.expanded = false
            dragWatchdog.start()
            root.startSystemMove()
        }
    }

    function handleRelease() {
        dragWatchdog.stop()
        if (dragStarted) {
            dragStarted = false
            isDragging = false
            dragCooldown = true
            cooldownTimer.start()
        }
        pressActive = false
    }

    Timer {
        id: expandTimer
        interval: 160
        onTriggered: {
            if (anyHover() && !isDragging && !dragCooldown && !quota.detailsOpen)
                root.expanded = true
        }
    }
    Timer {
        id: collapseTimer
        interval: 260
        onTriggered: {
            if (!anyHover() || isDragging || dragCooldown || quota.detailsOpen)
                root.expanded = false
        }
    }
    Timer {
        id: cooldownTimer
        interval: 300
        onTriggered: {
            dragCooldown = false
            if (anyHover() && !quota.detailsOpen) expandTimer.start()
        }
    }
    Timer {
        id: dragWatchdog
        interval: 900
        onTriggered: { if (isDragging) root.handleRelease() }
    }

    // Two offset shadow layers, no blur / ShaderEffect
    Item {
        z: -1
        Rectangle {
            x: 4; y: 8; width: 132; height: 132; radius: 66
            color: root.shadow
            opacity: 0.08
        }
        Rectangle {
            x: 2; y: 4; width: 136; height: 136; radius: 68
            color: root.shadow
            opacity: 0.04
        }
    }

    Rectangle {
        id: orb
        x: 6; y: 6; width: 128; height: 128; radius: 64
        gradient: Gradient {
            GradientStop { position: 0.0; color: root.surfaceOrbHi }
            GradientStop { position: 0.52; color: root.surfaceOrbMid }
            GradientStop { position: 1.0; color: root.surfaceOrbLo }
        }
        border.color: root.borderOuter
        border.width: 1

        // Inner highlight ring and top light ellipse
        Item {
            x: 0; y: 0; width: 128; height: 128
            Rectangle {
                x: 9; y: 9; width: 110; height: 110; radius: 55
                color: "transparent"
                border.color: root.highlight
                border.width: 1
                opacity: 0.65
            }
            Rectangle {
                x: 34; y: 14; width: 60; height: 16; radius: 8
                color: root.highlight
                opacity: 0.45
            }
        }

        Canvas {
            id: ring
            anchors.fill: parent
            antialiasing: true
            onPaint: {
                var ctx = getContext("2d")
                ctx.clearRect(0, 0, width, height)
                var cx = width / 2
                var cy = height / 2
                var r = 57
                ctx.lineCap = "round"
                ctx.setLineDash([])
                ctx.lineWidth = 3.5
                ctx.strokeStyle = root.track
                ctx.beginPath()
                ctx.arc(cx, cy, r, 0, Math.PI * 2)
                ctx.stroke()

                ctx.lineWidth = 1
                ctx.strokeStyle = "#8CFFFFFF"
                ctx.beginPath()
                ctx.arc(cx, cy, r - 3.2, 0, Math.PI * 2)
                ctx.stroke()

                if (quota.readFailed) {
                    ctx.setLineDash([4, 4])
                    ctx.lineWidth = 3
                    ctx.strokeStyle = root.progressError
                    ctx.beginPath()
                    ctx.arc(cx, cy, r, 0, Math.PI * 2)
                    ctx.stroke()
                    ctx.setLineDash([])
                    return
                }
                if (quota.remaining > 0) {
                    ctx.lineWidth = 3.5
                    ctx.strokeStyle = root.statusColor()
                    var start = -Math.PI / 2
                    var end = start + Math.PI * 2 * quota.remaining / 100
                    ctx.beginPath()
                    ctx.arc(cx, cy, r, start, end)
                    ctx.stroke()
                    ctx.fillStyle = root.statusColor()
                    ctx.beginPath()
                    ctx.arc(cx + r * Math.cos(end), cy + r * Math.sin(end), 2.5, 0, Math.PI * 2)
                    ctx.fill()
                }
            }
        }

        OrbText {
            id: orbText
            anchors.fill: parent
            opacity: 1
            visible: true
            lines: [
                (quota.readFailed || (quota.isRefreshing && !quota.hasUsage)) ? "--" : quota.remaining,
                (quota.readFailed || (quota.isRefreshing && !quota.hasUsage)) ? "--:--" : quota.countdown,
                quota.resetLabel.replace(/^重置 /, ""),
                quota.readFailed,
                !quota.hasUsage,
                quota.readFailed ? false : quota.remaining < 30
            ]
        }
    }

    // Capsule offset shadow
    Rectangle {
        x: 142; y: 34; width: 216; height: 80; radius: 40
        color: root.shadow
        opacity: 0.08
        visible: true
        z: -1
    }

    Rectangle {
        id: preview
        x: 140; y: 30; width: 216; height: 80; radius: 40
        opacity: 1
        visible: true
        Accessible.ignored: !root.expanded
        gradient: Gradient {
            GradientStop { position: 0.0; color: root.surfaceOrbHi }
            GradientStop { position: 0.52; color: root.surfaceOrbMid }
            GradientStop { position: 1.0; color: root.surfaceOrbLo }
        }
        border.color: root.borderOuter
        border.width: 1

        Rectangle { x: 40; y: 1; width: 136; height: 1; color: root.highlight; opacity: 0.7 }
        Rectangle { x: 108; y: 18; width: 1; height: 44; color: root.borderDivider }

        Item {
            id: leftCol
            x: 16; y: 0; width: 92; height: 80

            Text {
                x: 0; y: 16
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: "剩余额度"
                color: root.textMuted
                font.family: root.uiFont; font.pixelSize: 10; font.weight: Font.Normal
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }
            FontMetrics {
                id: capNumFm
                font.family: root.dataFont
                font.pixelSize: 22
                font.weight: Font.DemiBold
                font.hintingPreference: Font.PreferDefaultHinting
            }
            FontMetrics {
                id: capSymFm
                font.family: root.dataFont
                font.pixelSize: 12
                font.weight: Font.Medium
                font.hintingPreference: Font.PreferDefaultHinting
            }
            Item {
                id: pctGroup
                anchors.horizontalCenter: parent.horizontalCenter
                y: 32; height: 26
                width: capNumFm.advanceWidth(capPercent.text) + 1 + capSymFm.advanceWidth("%")
                Text {
                    id: capPercent
                    x: 0; y: 0
                    horizontalAlignment: Text.AlignHCenter
                    text: quota.readFailed ? "--" : quota.remaining
                    color: root.percentColor()
                    font.family: root.dataFont; font.pixelSize: 22; font.weight: Font.DemiBold
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                    Accessible.name: "剩余额度 " + (quota.readFailed ? "读取失败" : quota.remaining + "%")
                }
                Text {
                    x: parent.width - capSymFm.advanceWidth("%")
                    anchors.baseline: capPercent.baseline
                    text: "%"
                    color: root.percentColor()
                    font.family: root.dataFont; font.pixelSize: 12; font.weight: Font.Medium
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
            }
            Text {
                x: 0; y: 58
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: quota.readFailed ? "读取失败" : quota.sendStatus
                color: (quota.sendError.length > 0 || quota.readFailed) ? root.textDanger : root.textSecondary
                font.family: root.uiFont; font.pixelSize: 10; font.weight: Font.Medium
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                Accessible.name: "发送状态：" + text
            }
        }

        Item {
            id: rightCol
            x: 108; y: 0; width: 92; height: 80

            Text {
                x: 0; y: 16
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: "重置倒计时"
                color: root.textMuted
                font.family: root.uiFont; font.pixelSize: 10; font.weight: Font.Normal
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }
            Text {
                x: 0; y: 32
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: quota.readFailed ? "--:--" : quota.countdown
                color: root.textPrimary
                font.family: root.dataFont; font.pixelSize: 17; font.weight: Font.DemiBold
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                Accessible.name: "重置倒计时 " + text
            }
            Text {
                x: 0; y: 58
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: quota.resetLabel.replace(/^重置 /, "") + " 重置"
                color: quota.readFailed ? root.textDanger : root.textAccent
                font.family: root.uiFont; font.pixelSize: 10; font.weight: Font.Medium
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }
        }
    }

    MouseArea {
        id: orbArea
        x: 0; y: 0; width: 140; height: 140
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        cursorShape: root.isDragging ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        Accessible.role: Accessible.Button
        Accessible.name: "剩余额度 " + (quota.readFailed ? "读取失败" : quota.remaining + "%") + "，倒计时 " + quota.countdown
        Accessible.description: "双击查看详情"
        onEntered: root.beginHover()
        onExited: root.endHover()
        onPressed: root.handlePress(mouse)
        onPositionChanged: root.handleMove(mouse)
        onReleased: root.handleRelease()
        onCanceled: root.handleRelease()
        onDoubleClicked: quota.toggleDetails()
    }

    MouseArea {
        id: capsuleArea
        x: 140; y: 30; width: 216; height: 80
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        enabled: root.expanded
        cursorShape: root.isDragging ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        onEntered: root.beginHover()
        onExited: root.endHover()
        onPressed: root.handlePress(mouse)
        onPositionChanged: root.handleMove(mouse)
        onReleased: root.handleRelease()
        onCanceled: root.handleRelease()
        onDoubleClicked: quota.toggleDetails()
    }

    Connections {
        target: quota
        function onUsageChanged() { ring.requestPaint() }
        function onDetailsChanged() {
            if (quota.detailsOpen) {
                expandTimer.stop()
                collapseTimer.stop()
                root.expanded = false
            } else if (anyHover() && !isDragging && !dragCooldown) {
                collapseTimer.stop()
                expandTimer.start()
            }
        }
    }

    Window {
        id: details
        width: 360
        height: 300
        color: "transparent"
        flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        visible: quota.detailsOpen
        onVisibleChanged: { if (visible) placeDetails() }

        Shortcut {
            sequences: [StandardKey.Cancel, "Esc"]
            onActivated: quota.closeDetails()
        }

        function placeDetails() {
            var geo = quota.screenGeometryForPoint(root.x + 64, root.y + 64)
            var ax = geo[0], ay = geo[1], aw = geo[2], ah = geo[3]
            var margin = 12
            var minX = ax + margin, minY = ay + margin
            var maxX = ax + aw - width - margin, maxY = ay + ah - height - margin
            function clampX(v) { return Math.max(minX, Math.min(maxX, v)) }
            function clampY(v) { return Math.max(minY, Math.min(maxY, v)) }
            function fits(px, py) { return px >= minX && px <= maxX && py >= minY && py <= maxY }
            var cx = root.x + root.width / 2
            var cy = root.y + root.height / 2
            var candidates = [
                [cx - width / 2, root.y + root.height + margin],
                [cx - width / 2, root.y - height - margin],
                [root.x - width - margin, cy - height / 2],
                [root.x + root.width + margin, cy - height / 2]
            ]
            for (var i = 0; i < candidates.length; ++i) {
                var px = candidates[i][0], py = candidates[i][1]
                if (fits(px, py)) { x = px; y = py; return }
                var cxp = clampX(px), cyp = clampY(py)
                if (fits(cxp, cyp)) { x = cxp; y = cyp; return }
            }
            x = clampX(candidates[0][0])
            y = clampY(candidates[0][1])
        }

        Rectangle {
            x: 2; y: 4; width: 356; height: 294; radius: 16
            color: root.shadow; opacity: 0.08
            z: -1
        }

        Rectangle {
            anchors.fill: parent
            radius: 18
            color: root.panel
            border.color: root.borderOuter
            border.width: 1

            // Header band (52px) + 1px top light edge
            Rectangle { x: 1; y: 1; width: 358; height: 52; radius: 17; color: root.header }
            Rectangle { x: 1; y: 34; width: 358; height: 19; color: root.header }
            Rectangle { x: 40; y: 1; width: 280; height: 1; color: root.highlight; opacity: 0.7 }

            Rectangle { x: 18; y: 21; width: 8; height: 8; radius: 4; color: root.statusColor() }
            Text {
                x: 32; y: 17
                text: "额度监视"
                color: root.textPrimary
                font.family: root.uiFont; font.pixelSize: 14; font.weight: Font.DemiBold
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                Accessible.name: "额度监视详情"
            }

            MouseArea {
                x: 0; y: 0; width: 312; height: 52
                cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                onPressed: details.startSystemMove()
            }

            Item {
                x: 318; y: 6; width: 32; height: 32
                Rectangle {
                    id: closeBg
                    anchors.centerIn: parent
                    width: 28; height: 28; radius: 14
                    color: root.closeHover
                    opacity: closeArea.containsMouse ? 1 : 0
                    Behavior on opacity { NumberAnimation { duration: 80 } }
                }
                Text {
                    anchors.centerIn: parent
                    text: "×"
                    color: root.textMuted
                    font.family: root.uiFont; font.pixelSize: 20; font.weight: Font.Normal
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                MouseArea {
                    id: closeArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: quota.closeDetails()
                }
                Accessible.name: "关闭详情"
                Accessible.role: Accessible.Button
            }

            Rectangle {
                x: 16; y: 68; width: 328; height: 96; radius: 14
                color: root.inset
                border.color: root.borderPanel
                border.width: 1

                Text {
                    x: 16; y: 14; text: "剩余额度"
                    color: root.textMuted
                    font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Normal
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                FontMetrics {
                    id: cardNumFm
                    font.family: root.dataFont
                    font.pixelSize: 28
                    font.weight: Font.DemiBold
                    font.hintingPreference: Font.PreferDefaultHinting
                }
                Text {
                    id: cardPercent
                    x: 16; y: 32
                    text: quota.readFailed ? "--" : quota.remaining
                    color: root.percentColor()
                    font.family: root.dataFont; font.pixelSize: 28; font.weight: Font.DemiBold
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                    Accessible.name: "剩余额度 " + (quota.readFailed ? "读取失败" : quota.remaining + "%")
                }
                Text {
                    x: 16 + cardNumFm.advanceWidth(cardPercent.text) + 1
                    anchors.baseline: cardPercent.baseline
                    text: "%"
                    color: root.percentColor()
                    font.family: root.dataFont; font.pixelSize: 15; font.weight: Font.Medium
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                Text {
                    x: 16; y: 70
                    text: "已使用 " + (quota.readFailed ? "--" : quota.used) + "%"
                    color: root.textSecondary
                    font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Normal
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                Text {
                    x: 188; y: 14; text: "下次重置"
                    color: root.textMuted
                    font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Normal
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                Text {
                    x: 188; y: 34
                    text: quota.readFailed ? "--:--" : quota.countdown
                    color: root.textPrimary
                    font.family: root.dataFont; font.pixelSize: 17; font.weight: Font.DemiBold
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                    Accessible.name: "重置倒计时 " + text
                }
                Text {
                    x: 188; y: 70
                    text: quota.resetLabel.replace(/^重置 /, "") + " 重置"
                    color: quota.readFailed ? root.textDanger : root.textAccent
                    font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Medium
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
            }

            Text {
                x: 20; y: 190; text: "发送通道"
                color: root.textMuted
                font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Normal
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }
            Text {
                x: 178; y: 190; text: quota.channel
                color: root.textPrimary
                font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.DemiBold
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }
            Text {
                x: 20; y: 215; text: "下一条消息"
                color: root.textMuted
                font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Normal
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }
            Text {
                x: 316; y: 215; text: "111"
                horizontalAlignment: Text.AlignRight
                color: root.textPrimary
                font.family: root.dataFont; font.pixelSize: 11; font.weight: Font.DemiBold
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
            }

            // Fixed-height error slot to prevent layout jump
            Text {
                x: 20; y: 238; width: 320; height: 16
                text: quota.readError || quota.sendError
                color: root.textDanger
                font.family: root.uiFont; font.pixelSize: 10; font.weight: Font.Normal
                elide: Text.ElideRight
                font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                Accessible.name: "错误信息：" + text
            }

            Rectangle {
                id: refreshBtn
                x: 16; y: 258; width: 118; height: 30; radius: 8
                color: !refreshArea.enabled ? root.btnDisabled :
                       (refreshArea.pressed ? root.btnPrimaryPressed :
                        (refreshArea.containsMouse ? root.btnPrimaryHover : root.btnPrimary))
                border.color: !refreshArea.enabled ? root.borderDisabled : "transparent"
                border.width: !refreshArea.enabled ? 1 : 0
                Behavior on color { ColorAnimation { duration: 80 } }
                Behavior on border.color { ColorAnimation { duration: 80 } }
                Text {
                    anchors.centerIn: parent
                    anchors.verticalCenterOffset: refreshArea.pressed ? 1 : 0
                    text: quota.isRefreshing ? "刷新中…" : "刷新额度"
                    color: refreshArea.enabled ? root.textOnSolid : root.disabledText
                    font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.DemiBold
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                MouseArea {
                    id: refreshArea
                    anchors {
                        left: parent.left; right: parent.right
                        top: parent.top; bottom: parent.bottom
                        topMargin: -3; bottomMargin: -3
                    }
                    hoverEnabled: true
                    enabled: !quota.isRefreshing
                    cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                    onClicked: quota.refresh()
                }
                Accessible.name: quota.isRefreshing ? "刷新中" : "刷新额度"
                Accessible.role: Accessible.Button
            }

            Rectangle {
                id: sendBtn
                x: 146; y: 258; width: 128; height: 30; radius: 8
                color: !sendArea.enabled ? root.btnDisabled :
                       (sendArea.pressed ? "#DDE8DE" :
                        (sendArea.containsMouse ? root.inset : root.panel))
                border.color: !sendArea.enabled ? root.borderDisabled : root.borderPanel
                border.width: 1
                Behavior on color { ColorAnimation { duration: 80 } }
                Behavior on border.color { ColorAnimation { duration: 80 } }
                Text {
                    anchors.centerIn: parent
                    anchors.verticalCenterOffset: sendArea.pressed ? 1 : 0
                    text: quota.isSending ? "发送中…" : "发送测试 111"
                    color: sendArea.enabled ? root.textPrimary : root.disabledText
                    font.family: root.uiFont; font.pixelSize: 11; font.weight: Font.Normal
                    font.hintingPreference: Font.PreferDefaultHinting; renderType: Text.QtRendering
                }
                MouseArea {
                    id: sendArea
                    anchors {
                        left: parent.left; right: parent.right
                        top: parent.top; bottom: parent.bottom
                        topMargin: -3; bottomMargin: -3
                    }
                    hoverEnabled: true
                    enabled: !quota.isSending
                    cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                    onClicked: quota.sendTest()
                }
                Accessible.name: quota.isSending ? "发送中" : "发送测试 111"
                Accessible.role: Accessible.Button
            }
        }
    }

    Connections {
        target: root
        enabled: details.visible
        function onXChanged() { details.placeDetails() }
        function onYChanged() { details.placeDetails() }
        function onWidthChanged() { details.placeDetails() }
        function onHeightChanged() { details.placeDetails() }
    }
    Connections {
        target: root.Screen
        enabled: details.visible
        function onDesktopGeometryChanged() { details.placeDetails() }
    }
    Connections {
        target: details.Screen
        enabled: details.visible
        function onDesktopGeometryChanged() { details.placeDetails() }
    }
}
