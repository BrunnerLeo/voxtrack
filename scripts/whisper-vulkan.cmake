# whisper-rs-sys 0.15 copies whisper.cpp into Cargo OUT_DIR before configuring.
# Its copy_to_quant.comp includes rte.glsl twice in SET_ROWS builds. New glslc
# rejects the duplicate RoundingModeRTE and silently omits 16 shader variants.
# Guard that one include in the disposable build tree only. Never edit registry sources.
if(DEFINED ENV{OUT_DIR} AND GGML_VULKAN)
    file(TO_CMAKE_PATH "$ENV{OUT_DIR}/whisper.cpp" vox_whisper)
    if(CMAKE_CURRENT_SOURCE_DIR STREQUAL vox_whisper)
        set(vox_rte "${vox_whisper}/ggml/src/ggml-vulkan/vulkan-shaders/rte.glsl")
        if(EXISTS "${vox_rte}")
            file(READ "${vox_rte}" vox_source)
            if(NOT vox_source MATCHES "VOX_RTE_GLSL" AND vox_source MATCHES "#if RTE16" AND vox_source MATCHES "RoundingModeRTE")
                file(WRITE "${vox_rte}" "#ifndef VOX_RTE_GLSL\n#define VOX_RTE_GLSL\n${vox_source}\n#endif\n")
            endif()
        endif()
    endif()
endif()
