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

    property bool previewExpanded: false
    property string uiFont: Qt.platform.os === "osx" ? "PingFang SC" : "Microsoft YaHei"
    property string dataFont: Qt.platform.os === "osx" ? "SF Pro Display" : "Segoe UI"
    width: previewExpanded ? 320 : 140
    height: previewExpanded ? 96 : 140

    Behavior on width { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
    Behavior on height { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

    Timer { id: expandTimer; interval: 160; onTriggered: root.previewExpanded = true }
    Timer { id: collapseTimer; interval: 260; onTriggered: root.previewExpanded = false }

    Rectangle {
        id: orb
        x: root.previewExpanded ? 8 : 6
        y: root.previewExpanded ? 8 : 6
        width: root.previewExpanded ? 80 : 128
        height: width
        radius: width / 2
        gradient: Gradient {
            GradientStop { position: 0.0; color: "#EAFBF9F5" }
            GradientStop { position: 0.52; color: "#DDF5F2EC" }
            GradientStop { position: 1.0; color: "#CBEAE6DE" }
        }
        border.color: root.previewExpanded ? "#9AB5A5" : "#B8C6BF"
        border.width: root.previewExpanded ? 2 : 1
        Behavior on x { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on y { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on width { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on height { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

        Rectangle {
            anchors.centerIn: parent
            width: parent.width + 8
            height: width
            radius: width / 2
            color: "#526A5D"
            opacity: root.previewExpanded ? 0.02 : 0.06
            z: -1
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
                var r = Math.max(24, width / 2 - (root.previewExpanded ? 11 : 8))
                ctx.lineWidth = 4
                ctx.lineCap = "round"
                ctx.strokeStyle = "#50615B"
                ctx.beginPath()
                ctx.arc(cx, cy, r, 0, Math.PI * 2)
                ctx.stroke()
                if (quota.remaining > 0) {
                    ctx.strokeStyle = "#4E8A68"
                    ctx.beginPath()
                    ctx.arc(cx, cy, r, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * quota.remaining / 100)
                    ctx.stroke()
                }
            }
            onWidthChanged: requestPaint()
            onHeightChanged: requestPaint()
        }

        OrbText {
            anchors.fill: parent
            visible: !root.previewExpanded
            lines: [quota.remaining + "%", quota.countdown,
                    quota.resetLabel.replace(/^重置 /, ""), quota.error.length > 0]
        }
    }

    Rectangle {
        id: preview
        visible: root.previewExpanded
        x: 98
        y: 8
        width: 214
        height: 80
        radius: 40
        color: "#E6F7F4EE"
        border.color: "#AFC3BA"
        border.width: 1
        opacity: root.previewExpanded ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 120 } }
        Text { x: 20; y: 16; text: "剩余"; color: "#667067"; font.family: root.uiFont; font.pixelSize: 11; font.hintingPreference: Font.PreferFullHinting; renderType: Text.QtRendering }
        Text { x: 20; y: 33; text: quota.remaining + "%"; color: "#4B7857"; font.family: root.uiFont; font.pixelSize: 22; font.bold: true; font.hintingPreference: Font.PreferFullHinting; renderType: Text.QtRendering }
        Rectangle { x: 91; y: 18; width: 1; height: 44; color: "#B9C9C1" }
        Text { x: 111; y: 16; text: "重置倒计时"; color: "#667067"; font.family: root.uiFont; font.pixelSize: 11; font.hintingPreference: Font.PreferFullHinting; renderType: Text.QtRendering }
        Text { x: 111; y: 34; text: quota.countdown; color: "#27332C"; font.family: "Consolas"; font.pixelSize: 16; font.bold: true; font.hintingPreference: Font.PreferFullHinting; renderType: Text.QtRendering }
        Text { x: 20; y: 57; text: quota.sendStatus; color: quota.error.length > 0 ? "#B34E4E" : "#4B7857"; font.family: root.uiFont; font.pixelSize: 10; font.bold: true; font.hintingPreference: Font.PreferFullHinting; renderType: Text.QtRendering }
        Text { x: 111; y: 57; text: quota.resetLabel; color: "#547866"; font.family: root.uiFont; font.pixelSize: 10; font.bold: true; font.hintingPreference: Font.PreferFullHinting; renderType: Text.QtRendering }
    }

    MouseArea {
        id: mouseArea
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        onEntered: { collapseTimer.stop(); expandTimer.start() }
        onExited: { expandTimer.stop(); collapseTimer.start() }
        onPressed: root.startSystemMove()
        onDoubleClicked: quota.toggleDetails()
    }

    Connections { target: quota; function onUsageChanged() { ring.requestPaint() } }

    Window {
        id: details
        width: 360
        height: 300
        color: "transparent"
        flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        visible: quota.detailsOpen
        onVisibleChanged: {
            if (visible) {
                placeDetails()
            }
        }

        function placeDetails() {
            var margin = 12
            var screenWidth = Screen.desktopAvailableWidth
            var screenHeight = Screen.desktopAvailableHeight
            var centeredX = root.x + (root.width - width) / 2
            x = Math.max(margin, Math.min(screenWidth - width - margin, centeredX))
            var belowY = root.y + root.height + margin
            if (belowY + height <= screenHeight - margin) {
                y = belowY
            } else {
                y = Math.max(margin, root.y - height - margin)
            }
        }

        Rectangle {
            anchors.fill: parent
            radius: 18
            color: "#0F172A"
            border.color: "#334155"
            border.width: 1
            Rectangle { x: 1; y: 1; width: parent.width - 2; height: 52; radius: 17; color: "#111827" }
            MouseArea { x: 0; y: 0; width: parent.width - 48; height: 54; onPressed: details.startSystemMove() }
            Text { x: 18; y: 17; text: "● 额度监视"; color: "#F8FAFC"; font.family: root.uiFont; font.pixelSize: 14; font.bold: true; renderType: Text.QtRendering }
            Text { x: 328; y: 12; text: "×"; color: "#94A3B8"; font.pixelSize: 24; renderType: Text.QtRendering; MouseArea { anchors.fill: parent; onClicked: quota.closeDetails() } }

            Rectangle {
                x: 16; y: 68; width: 328; height: 96; radius: 14; color: "#111827"; border.color: "#26364F"; border.width: 1
                Text { x: 18; y: 13; text: "剩余额度"; color: "#94A3B8"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
                Text { x: 18; y: 30; text: quota.remaining + "%"; color: "#22C55E"; font.family: root.uiFont; font.pixelSize: 28; font.bold: true; renderType: Text.QtRendering }
                Text { x: 19; y: 70; text: "已使用 " + quota.used + "%"; color: "#94A3B8"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
                Text { x: 174; y: 13; text: "下次重置"; color: "#94A3B8"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
                Text { x: 174; y: 34; text: quota.countdown; color: "#F8FAFC"; font.family: "Consolas"; font.pixelSize: 17; font.bold: true; renderType: Text.QtRendering }
                Text { x: 174; y: 70; text: quota.resetLabel; color: "#38BDF8"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
            }

            Text { x: 20; y: 184; text: "发送通道"; color: "#94A3B8"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
            Text { x: 178; y: 184; text: quota.channel; color: "#F8FAFC"; font.family: root.uiFont; font.pixelSize: 11; font.bold: true; renderType: Text.QtRendering }
            Text { x: 20; y: 209; text: "下一条消息"; color: "#94A3B8"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
            Text { x: 296; y: 209; text: "111"; color: "#F8FAFC"; font.family: "Consolas"; font.pixelSize: 11; font.bold: true; renderType: Text.QtRendering }
            Text { x: 20; y: 233; text: quota.error; color: "#F87171"; font.family: root.uiFont; font.pixelSize: 10; elide: Text.ElideRight; width: 320; renderType: Text.QtRendering }

            Rectangle {
                x: 16; y: 258; width: 118; height: 30; radius: 8; color: "#22C55E"
                Text { anchors.centerIn: parent; text: "刷新额度"; color: "#052E16"; font.family: root.uiFont; font.pixelSize: 11; font.bold: true; renderType: Text.QtRendering }
                MouseArea { anchors.fill: parent; onClicked: quota.refresh() }
            }
            Rectangle {
                x: 146; y: 258; width: 128; height: 30; radius: 8; color: "#1E293B"
                Text { anchors.centerIn: parent; text: "发送测试 111"; color: "#F8FAFC"; font.family: root.uiFont; font.pixelSize: 11; renderType: Text.QtRendering }
                MouseArea { anchors.fill: parent; onClicked: quota.sendTest() }
            }
        }
    }
}
