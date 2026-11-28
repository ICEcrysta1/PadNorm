#ifndef VIIPER_RAW_PASSTHROUGH_H
#define VIIPER_RAW_PASSTHROUGH_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* Virtual USB DualSense / Edge HID. Buffers belong to the caller and are valid during the call.
 * Callbacks must not unwind/panic, retain pointers, or reenter removal functions.
 * They must finish in bounded time; userdata stays alive through removal/close.
 * Output/set: 0 success, negative Linux USB errno failure (e.g. -32 STALL).
 * Get: actual byte count including report ID, or negative Linux USB errno.
 * A callback error is returned to the USB/IP host, never reported as success.
 */
typedef int32_t (*VIIPERRawOutputCallback)(void* userdata, const uint8_t* report, uint32_t length);
typedef int32_t (*VIIPERRawGetFeatureCallback)(void* userdata, uint8_t report_id, uint8_t* report, uint32_t capacity);
typedef int32_t (*VIIPERRawSetFeatureCallback)(void* userdata, const uint8_t* report, uint32_t length);

/* 返回有效服务句柄的实际监听端口；NewUSBServer可使用127.0.0.1:0由系统分配。 */
uint16_t GetUSBServerPort(uintptr_t server);

/* All callbacks are installed before auto-attach. Descriptor bytes are copied.
 * descriptor_length=0 selects the built-in USB layout for a Bluetooth source.
 * Standard VID:PID 054c:0ce6; Edge 054c:0df2.
 * HID interface 0, IN 84/OUT 03, 64-byte report ID 1 input.
 * usb_speed is USB/IP 2=full, 3=high; b_interval is the virtual endpoint value.
 * A successful submit copies the entire report into a FIFO; no field changes,
 * synthetic reports, deadzone, frame coalescing, or deliberate rate limit.
 */
uint8_t CreateDualSenseRawDevice(uintptr_t server, uintptr_t* out_device,
    uint32_t bus, uint8_t auto_attach, const uint8_t* report_descriptor,
    uint32_t descriptor_length, uint32_t usb_speed, uint8_t b_interval,
    void* userdata, VIIPERRawOutputCallback output,
    VIIPERRawGetFeatureCallback get_feature, VIIPERRawSetFeatureCallback set_feature);
uint8_t CreateDualSenseEdgeRawDevice(uintptr_t server, uintptr_t* out_device,
    uint32_t bus, uint8_t auto_attach, const uint8_t* report_descriptor,
    uint32_t descriptor_length, uint32_t usb_speed, uint8_t b_interval,
    void* userdata, VIIPERRawOutputCallback output,
    VIIPERRawGetFeatureCallback get_feature, VIIPERRawSetFeatureCallback set_feature);
/* 对 auto_attach=0 的设备先提交首帧，再调用此函数挂接到本机。 */
uint8_t AttachDualSenseRawDevice(uintptr_t device);
/* 保留原提交 ABI；两种创建入口返回的设备均使用此函数。 */
uint8_t SubmitDualSenseEdgeRawInput(uintptr_t device, const uint8_t* report, uint32_t length);

/* Reuse RemoveDualSenseDevice, RemoveUSBBus and CloseUSBServer from libVIIPER.h.
 * Do not unload the Go DLL. Remove devices/busses before closing the server.
 */
#ifdef __cplusplus
}
#endif
#endif
