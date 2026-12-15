// ABI smoke check for the Zyrax Vulkan layer.
//
// Loads the given layer library directly (no Vulkan instance needed), verifies
// the loader interface negotiation and that the hook entry points resolve.
// Build it for the architecture you want to check, e.g. `cc -m32`.
#include <dlfcn.h>
#include <stdio.h>
#include <vulkan/vk_layer.h>

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: %s <layer.so>\n", argv[0]);
        return 2;
    }
    void *handle = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
        fprintf(stderr, "dlopen: %s\n", dlerror());
        return 3;
    }
    PFN_vkNegotiateLoaderLayerInterfaceVersion negotiate =
        (PFN_vkNegotiateLoaderLayerInterfaceVersion)dlsym(
            handle, "vkNegotiateLoaderLayerInterfaceVersion");
    if (!negotiate) {
        fprintf(stderr, "missing vkNegotiateLoaderLayerInterfaceVersion\n");
        return 4;
    }
    VkNegotiateLayerInterface iface;
    iface.sType = LAYER_NEGOTIATE_INTERFACE_STRUCT;
    iface.pNext = NULL;
    iface.loaderLayerInterfaceVersion = 2;
    iface.pfnGetInstanceProcAddr = NULL;
    iface.pfnGetDeviceProcAddr = NULL;
    iface.pfnGetPhysicalDeviceProcAddr = NULL;
    VkResult res = negotiate(&iface);
    if (res != VK_SUCCESS) {
        fprintf(stderr, "negotiate failed: %d\n", res);
        return 5;
    }
    if (iface.loaderLayerInterfaceVersion != 2 || !iface.pfnGetInstanceProcAddr ||
        !iface.pfnGetDeviceProcAddr) {
        fprintf(stderr, "incomplete interface (version=%u gipa=%p gdpa=%p)\n",
                iface.loaderLayerInterfaceVersion, (void *)iface.pfnGetInstanceProcAddr,
                (void *)iface.pfnGetDeviceProcAddr);
        return 6;
    }
    if (!iface.pfnGetInstanceProcAddr(NULL, "vkCreateInstance") ||
        !iface.pfnGetInstanceProcAddr(NULL, "vkGetInstanceProcAddr")) {
        fprintf(stderr, "vkGetInstanceProcAddr did not resolve create instance\n");
        return 7;
    }
    if (!iface.pfnGetDeviceProcAddr(NULL, "vkCreateSwapchainKHR") ||
        !iface.pfnGetDeviceProcAddr(NULL, "vkQueuePresentKHR")) {
        fprintf(stderr, "vkGetDeviceProcAddr did not resolve hooks\n");
        return 8;
    }
    printf("ok: negotiated v%u, hooks resolve\n", iface.loaderLayerInterfaceVersion);
    dlclose(handle);
    return 0;
}
